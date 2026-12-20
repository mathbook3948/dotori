//! A site's HTTP login prompt, shown over the page, and the name and password the owner gives it.

use dotori_link::screen::ScreenLine;
use gpui::AnyElement;
use gpui::Context;
use gpui::Entity;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::KeyDownEvent;
use gpui::MouseButton;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use serde_json::Value;
use serde_json::json;

use crate::window::focus::TabStopExt;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::line::line;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::words::words;

use super::ANSWERED_KEPT;
use super::Mode;
use super::ScreenView;

impl ScreenView {
    /// The site that asks the owner to log in, whether the last try failed, and the fields the
    /// owner types into.
    pub(crate) fn login(&self) -> Option<(String, bool, Entity<TextInput>, Entity<TextInput>)> {
        let asked = self.asked_login.as_ref()?;
        let (name, secret) = self.login.clone()?;
        let origin = asked
            .get("origin")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let site = origin
            .split_once("://")
            .map_or(origin, |(_, host)| host)
            .to_owned();
        let again = asked.get("again").and_then(Value::as_bool) == Some(true);
        Some((site, again, name, secret))
    }

    pub(super) fn login_card(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let asked = self.asked_login.as_ref()?;
        let again = asked.get("again").and_then(Value::as_bool) == Some(true);
        let origin = asked
            .get("origin")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let site = origin
            .split_once("://")
            .map_or(origin, |(_, host)| host)
            .to_owned();
        let realm = asked
            .get("realm")
            .and_then(Value::as_str)
            .filter(|realm| !realm.is_empty())
            .map(|realm| {
                div()
                    .px_1p5()
                    .rounded_sm()
                    .bg(theme.bubble)
                    .text_xs()
                    .text_color(theme.muted)
                    .child(SharedString::from(realm.to_owned()))
            });
        let (name, secret) = match &self.login {
            Some((name, secret)) => (Some(name.clone()), Some(secret.clone())),
            None => (None, None),
        };
        let field = |id: &'static str, label: &'static str, input: Option<Entity<TextInput>>| {
            let target = input.clone();
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.muted)
                        .child(label),
                )
                .child(
                    div()
                        .id(id)
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .bg(theme.canvas)
                        .border_1()
                        .border_color(theme.line)
                        .cursor_text()
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            if let Some(input) = &target {
                                window.focus(&input.focus_handle(cx));
                            }
                            cx.stop_propagation();
                        })
                        .children(input),
                )
        };
        let next = secret.clone();
        div()
            .id("login")
            .occlude()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x0000_0033))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .w(px(340.))
                    .p_5()
                    .rounded_2xl()
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.line)
                    .shadow_lg()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .size(px(36.))
                                    .rounded_full()
                                    .bg(theme.selection)
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .child(
                                                div()
                                                    .w(px(12.))
                                                    .h(px(10.))
                                                    .border_2()
                                                    .border_b_0()
                                                    .border_color(theme.primary)
                                                    .rounded_t_full(),
                                            )
                                            .child(
                                                div()
                                                    .w(px(18.))
                                                    .h(px(13.))
                                                    .rounded_sm()
                                                    .bg(theme.primary),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .text_base()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(words().screen.login_title),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.muted)
                                                    .child(line(SharedString::from(site))),
                                            )
                                            .children(realm),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(
                                field("login-name", words().screen.login_name, name).on_action(
                                    move |_: &Submit, window, cx| {
                                        if let Some(next) = &next {
                                            window.focus(&next.focus_handle(cx));
                                        }
                                    },
                                ),
                            )
                            .child(
                                field("login-secret", words().screen.login_secret, secret)
                                    .on_action(cx.listener(|view, _: &Submit, window, cx| {
                                        view.log_in(window, cx)
                                    })),
                            ),
                    )
                    .when(again, |card| {
                        card.child(
                            div()
                                .px_3()
                                .py_1p5()
                                .rounded_lg()
                                .bg(theme.danger_soft)
                                .text_color(theme.danger)
                                .text_xs()
                                .child(words().screen.login_failed),
                        )
                    })
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted)
                            .child(words().screen.login_kept),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                div()
                                    .id("login-cancel")
                                    .px_3()
                                    .py_1p5()
                                    .rounded_lg()
                                    .cursor_pointer()
                                    .text_color(theme.muted)
                                    .hover(|cancel| cancel.bg(theme.canvas))
                                    .child(words().screen.cancel)
                                    .in_tab_order(theme)
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.answer_login(None, window, cx);
                                    })),
                            )
                            .child(
                                div()
                                    .id("login-go")
                                    .px_4()
                                    .py_1p5()
                                    .rounded_lg()
                                    .cursor_pointer()
                                    .main_button(theme)
                                    .hover(|go| go.opacity(0.9))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(words().screen.log_in)
                                    .in_tab_order(theme)
                                    .on_click(
                                        cx.listener(|view, _, window, cx| view.log_in(window, cx)),
                                    ),
                            ),
                    ),
            )
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    view.answer_login(None, window, cx);
                    cx.stop_propagation();
                }
            }))
            .into_any_element()
            .into()
    }

    pub(crate) fn log_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((name, secret)) = &self.login else {
            return;
        };
        let given = (
            name.read(cx).text().to_owned(),
            secret.read(cx).text().to_owned(),
        );
        self.answer_login(Some(given), window, cx);
    }

    pub(crate) fn answer_login(
        &mut self,
        given: Option<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self
            .asked_login
            .as_ref()
            .and_then(|login| login.get("id"))
            .and_then(Value::as_u64)
        else {
            return;
        };
        self.say(match given {
            Some((username, password)) => ScreenLine::Auth
                .line(json!({ "id": id, "username": username, "password": password })),
            None => ScreenLine::Auth.line(json!({ "id": id, "cancel": true })),
        });
        if self.answered.len() >= ANSWERED_KEPT {
            self.answered.remove(0);
        }
        self.answered.push(id);
        self.asked_login = None;
        self.login = None;
        if self.mode == Mode::Owner {
            window.focus(&self.focus);
        }
        cx.notify();
    }
}
