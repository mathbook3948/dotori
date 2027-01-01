//! The box the owner types in, and sending what they wrote.

use std::path::PathBuf;

use dotori_link::window::FromWindow;
use gpui::AnyElement;
use gpui::App;
use gpui::ClickEvent;
use gpui::Context;
use gpui::ElementId;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::KeyDownEvent;
use gpui::MouseButton;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use crate::window::attach;
use crate::window::focus::TabStopExt;
use crate::window::icons::CLOSE_ICON;
use crate::window::icons::PLUS_ICON;
use crate::window::input::Submit;
use crate::window::parts::glyph_button;
use crate::window::parts::icon_button;
use crate::window::reply;
use crate::window::spaced;
use crate::window::surface::Outline;
use crate::window::surface::SurfaceExt;
use crate::window::surface::framed;
use crate::window::surface::hairline;
use crate::window::theme::Theme;
use crate::window::tokens::COMPOSER_RADIUS;
use crate::window::tokens::STATUS_HEIGHT;
use crate::words::words;

use super::ChatView;
use super::LinkState;
use super::SEND_SIDE;
use crate::window::motion::now;

const COMPOSER_INSET: f32 = 6.;

impl ChatView {
    pub(super) fn submit(&mut self, _: &Submit, _: &mut Window, cx: &mut Context<Self>) {
        self.send(cx);
    }

    pub(super) fn send(&mut self, cx: &mut Context<Self>) {
        if self.stop_dictating(cx) || !matches!(self.link, LinkState::Connected) {
            return;
        }
        let files = !self.drafts.is_empty();
        let text = self.input.update(cx, |input, cx| {
            if input.composing() || (input.text().trim().is_empty() && !files) {
                None
            } else {
                Some(input.take(cx))
            }
        });
        if let Some(text) = text {
            let quote = self.replying.take();
            let files = self
                .drafts
                .drain(..)
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            dotori_native::let_any_process_come_to_front();
            let _ = self.say.send(FromWindow::Say {
                text,
                files,
                carried: Vec::new(),
                quote,
                id: None,
                topic: self.topic.clone(),
            });
            self.leave_earlier(cx);
            self.go_down(now(cx));
            self.put_off_cards(cx);
            cx.notify();
        }
    }

    fn put_off_cards(&mut self, cx: &mut Context<Self>) {
        self.screen.update(cx, |screen, cx| {
            screen.card_later(cx);
            screen.put_off_ask(cx);
        });
        self.put_off_forms(cx);
        self.screen_changed(cx);
    }

    /// Whether the button at the end of the composer is the microphone: while nothing is written
    /// or waiting to be sent, and for as long as dictation runs.
    pub(super) fn offers_microphone(&self, cx: &App) -> bool {
        self.ears.is_some()
            && (self.dictating.on()
                || (self.input.read(cx).text().trim().is_empty() && self.drafts.is_empty()))
    }

    fn microphone_or_send(&self, ready: bool, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        if self.offers_microphone(cx) {
            return self.microphone(theme, cx).into_any_element();
        }
        div()
            .id("send")
            .debug_selector(|| String::from("send"))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(SEND_SIDE))
            .rounded_full()
            .bg(theme.bubble)
            .text_color(theme.muted)
            .font_weight(FontWeight::BOLD)
            .when(ready, |send| {
                send.main_button(theme)
                    .cursor_pointer()
                    .hover(|send| send.opacity(0.9))
            })
            .child("↑")
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.send(cx)))
            .into_any_element()
    }

    pub(super) fn composer(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let ready = matches!(self.link, LinkState::Connected)
            && (!self.input.read(cx).text().trim().is_empty() || !self.drafts.is_empty());
        let status = self.status();
        let focus = self.input.focus_handle(cx);
        let width = hairline(window);
        div()
            .flex_none()
            .px_4()
            .pt_2()
            .map(|composer| {
                if status.is_some() {
                    composer
                } else {
                    composer.pb(px(STATUS_HEIGHT))
                }
            })
            .child(framed(
                theme,
                Outline::Clear,
                COMPOSER_RADIUS - width,
                width,
                div()
                    .id("composer")
                    .debug_selector(|| String::from("composer"))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p(px(COMPOSER_INSET))
                    .rounded(px(COMPOSER_RADIUS) - px(width))
                    .card(theme)
                    .cursor_text()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |view, _, window, cx| {
                            window.focus(&focus, cx);
                            cx.stop_propagation();
                            if view.selection.clear() {
                                cx.notify();
                            }
                        }),
                    )
                    .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "escape" && view.cancel_dictating(cx) {
                            cx.stop_propagation();
                        } else if event.keystroke.key == "escape" && view.replying.is_some() {
                            view.stop_replying(window, cx);
                            cx.stop_propagation();
                        }
                    }))
                    .when_some(self.replying.as_ref(), |composer, quote| {
                        composer.child(reply::answering(
                            theme,
                            quote,
                            px(COMPOSER_RADIUS - COMPOSER_INSET) - px(width),
                            icon_button("reply-off", CLOSE_ICON, words().chat.reply_off, theme)
                                .in_tab_order(theme)
                                .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                                    cx.stop_propagation();
                                    view.stop_replying(window, cx);
                                })),
                        ))
                    })
                    .when(!self.drafts.is_empty(), |composer| {
                        composer.child(spaced::wrapping().gap_2().p_1().children(
                            self.drafts.iter().enumerate().map(|(at, path)| {
                                let taken = path.clone();
                                let view = cx.entity().downgrade();
                                let shown = self.drawn(path, attach::Size::Small, cx);
                                let picture = matches!(shown, attach::Shown::Picture(_));
                                let looked = path.clone();
                                attach::chip(
                                    ElementId::from(SharedString::from(format!("draft-{at}"))),
                                    path,
                                    shown,
                                    attach::Size::Small,
                                    theme,
                                    Some(Box::new(move |_, _, cx| {
                                        let _ =
                                            view.update(cx, |view, cx| view.take_off(&taken, cx));
                                    })),
                                )
                                .when(picture, |chip| {
                                    chip.cursor_pointer()
                                        .in_tab_order(theme)
                                        .on_click(cx.listener(
                                            move |view, _: &ClickEvent, window, cx| {
                                                let beside = view.drafts.clone();
                                                view.look_at(
                                                    &looked,
                                                    beside.iter().map(PathBuf::as_path),
                                                    window,
                                                    cx,
                                                );
                                            },
                                        ))
                                })
                            }),
                        ))
                    })
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .size(px(SEND_SIDE))
                                    .child(
                                        glyph_button(
                                            "attach",
                                            PLUS_ICON,
                                            words().chat.attach,
                                            theme,
                                        )
                                        .in_tab_order(theme)
                                        .on_click(
                                            cx.listener(|view, _: &ClickEvent, window, cx| {
                                                cx.stop_propagation();
                                                view.choose_files(window, cx)
                                            }),
                                        ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .py(px(6.))
                                    .child(self.input.clone()),
                            )
                            .child(self.microphone_or_send(ready, theme, cx)),
                    ),
            ))
            .children(status.map(|status| {
                div()
                    .flex()
                    .items_center()
                    .min_h(px(STATUS_HEIGHT))
                    .px_2()
                    .text_size(px(11.))
                    .line_height(px(14.))
                    .text_color(theme.text)
                    .child(status)
            }))
    }
}
