//! The menu a right click on a line opens: copying the line and answering it, and going to the
//! line a reply quotes.

use dotori_link::quote::QuoteForm;
use dotori_link::window::ToWindow;
use gpui::ClickEvent;
use gpui::ClipboardItem;
use gpui::Context;
use gpui::Focusable;
use gpui::KeyDownEvent;
use gpui::MouseDownEvent;
use gpui::Pixels;
use gpui::Point;
use gpui::Window;
use gpui::anchored;
use gpui::deferred;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use super::ChatView;
use super::EDGE;
use super::Follow;
use super::HEAD;
use super::Jump;
use super::TURN_SPACE;
use crate::window::focus::TabStopExt;
use crate::window::icons::COPY_ICON;
use crate::window::icons::REPLY_ICON;
use crate::window::motion::now;
use crate::window::parts::COPIED_FOR;
use crate::window::reply;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::words::words;

impl ChatView {
    pub(super) fn copy(&mut self, n: usize, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = Some(n);
        self.turned = Some(n);
        self.leaving.remove(&n);
        self._uncopy = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            let _ = view.update(cx, |view, cx| {
                if view.copied == Some(n) {
                    view.copied = None;
                    view.let_go(n, cx);
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    pub(super) fn open_menu(
        &mut self,
        n: usize,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = Some((n, at));
        window.focus(&self.menu_focus);
        cx.notify();
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            window.focus(&self.input.focus_handle(cx));
            cx.notify();
        }
    }

    fn reply_to(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.replying = self.line_at(n).and_then(reply::quote_of);
        self.close_menu(window, cx);
    }

    pub(super) fn stop_replying(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.replying = None;
        window.focus(&self.input.focus_handle(cx));
        cx.notify();
    }

    pub(super) fn go_to_quoted(&mut self, quote: &QuoteForm, cx: &mut Context<Self>) {
        let earlier = self
            .earlier
            .as_ref()
            .and_then(|earlier| Some(earlier.first + reply::quoted_line(&earlier.lines, quote)?));
        if let Some(n) = earlier.or_else(|| reply::quoted_line(&self.lines, quote)) {
            self.go_to_line(n, cx);
        }
    }

    pub(super) fn go_to_line(&mut self, n: usize, cx: &mut Context<Self>) {
        if !Self::is_earlier(n) {
            self.leave_earlier(cx);
            self.follow = Follow::Off;
        }
        self.turning().stop();
        let above = px(HEAD + TURN_SPACE);
        let n = n - self.first_line();
        let shown = self.feed().bounds();
        match self.feed().bounds_for_item(n + 1) {
            Some(line) => {
                self.jump = Some(Jump {
                    began: now(cx),
                    distance: line.top() - shown.top() - above,
                    gone: px(0.),
                });
            }
            None => {
                self.jump = None;
                self.feed().show_line(n, above);
            }
        }
        cx.notify();
    }

    pub(super) fn line_menu(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let (n, at) = self.menu?;
        let copied = match self.line_at(n)? {
            ToWindow::Owner { text, .. } | ToWindow::Reply { text, .. } => text.clone(),
            _ => return None,
        };
        Some(
            deferred(
                anchored()
                    .position(at)
                    .snap_to_window_with_margin(px(EDGE))
                    .child(
                        div()
                            .id("line-menu")
                            .debug_selector(|| String::from("line-menu"))
                            .occlude()
                            .track_focus(&self.menu_focus)
                            .w(px(reply::MENU_WIDTH))
                            .p(px(reply::MENU_EDGE))
                            .flex()
                            .flex_col()
                            .rounded_lg()
                            .card(theme)
                            .text_color(theme.text)
                            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                                if event.keystroke.key == "escape" {
                                    view.close_menu(window, cx);
                                    cx.stop_propagation();
                                }
                            }))
                            .on_mouse_down_out(cx.listener(
                                |view, _: &MouseDownEvent, window, cx| view.close_menu(window, cx),
                            ))
                            .child(
                                reply::menu_row(
                                    theme,
                                    "menu-reply",
                                    REPLY_ICON,
                                    words().chat.reply,
                                )
                                .in_tab_order(theme)
                                .on_click(cx.listener(
                                    move |view, _: &ClickEvent, window, cx| {
                                        view.reply_to(n, window, cx);
                                    },
                                )),
                            )
                            .when(!copied.trim().is_empty(), |menu| {
                                menu.child(
                                    reply::menu_row(
                                        theme,
                                        "menu-copy",
                                        COPY_ICON,
                                        words().common.copy,
                                    )
                                    .in_tab_order(theme)
                                    .on_click(cx.listener(
                                        move |view, _: &ClickEvent, window, cx| {
                                            view.close_menu(window, cx);
                                            view.copy(n, copied.clone(), cx);
                                        },
                                    )),
                                )
                            }),
                    ),
            )
            .with_priority(1),
        )
    }
}
