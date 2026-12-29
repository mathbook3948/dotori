use dotori_core::llm::Failure;
use dotori_link::window::FromWindow;
use gpui::ClickEvent;
use gpui::Context;
use gpui::FontWeight;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use crate::window::focus::TabStopExt;
use crate::window::icons::CHEVRON_ICON;
use crate::window::icons::CHEVRON_UP_ICON;
use crate::window::icons::ERROR_ICON;
use crate::window::motion::MESSAGE_ENTER;
use crate::window::parts::Card;
use crate::window::parts::card;
use crate::window::select::Pen;
use crate::window::settings::Part;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::words::words;

use super::super::ChatView;
use super::super::ROW_ICON;
use super::super::entering;
use super::super::unfold::Place;
use crate::window::motion::now;

fn remedies(failure: Failure) -> (Remedy, Option<Remedy>) {
    match failure {
        Failure::Key => (Remedy::Settings, None),
        Failure::Missing | Failure::NoAgent => (Remedy::Retry, Some(Remedy::Settings)),
        Failure::Busy | Failure::Unreachable | Failure::Unfinished | Failure::Other => {
            (Remedy::Retry, None)
        }
    }
}

#[derive(Clone, Copy)]
enum Remedy {
    Retry,
    Settings,
}

impl ChatView {
    pub(in crate::window::chat) fn failure_card_view(
        &self,
        theme: &Theme,
        n: usize,
        (failure, detail): (Failure, &str),
        topic: Option<&str>,
        pen: &Pen,
        cx: &mut Context<Self>,
    ) -> Card {
        let chat = &words().chat;
        let (main, quiet) = remedies(failure);
        let button = |remedy: Remedy, main: bool, cx: &mut Context<Self>| {
            let (key, label) = match remedy {
                Remedy::Retry => ("failure-retry", chat.retry),
                Remedy::Settings => ("failure-settings", chat.open_settings),
            };
            div()
                .id((key, n))
                .debug_selector(|| key.to_owned())
                .flex_none()
                .px_4()
                .py_1p5()
                .rounded_md()
                .cursor_pointer()
                .when(main, |button| {
                    button
                        .main_button(theme)
                        .font_weight(FontWeight::SEMIBOLD)
                        .hover(|button| button.opacity(0.9))
                })
                .when(!main, |button| {
                    button
                        .bg(theme.bubble)
                        .text_color(theme.text)
                        .font_weight(FontWeight::MEDIUM)
                        .hover(|button| button.bg(theme.selection))
                })
                .child(label)
                .in_tab_order(theme)
                .on_click(cx.listener({
                    let topic = topic.map(str::to_owned);
                    move |view, _: &ClickEvent, window, cx| {
                        match remedy {
                            Remedy::Retry => {
                                dotori_native::let_any_process_come_to_front();
                                let _ = view.say.send(FromWindow::Retry {
                                    topic: topic.clone(),
                                });
                            }
                            Remedy::Settings => view.open_settings(Some(Part::Model), window, cx),
                        }
                        cx.notify();
                    }
                }))
        };
        let opened = self
            .failure_open
            .and_then(|(at, since)| (at == n).then_some(since));
        let toggle = div()
            .id(("failure-details", n))
            .debug_selector(|| String::from("failure-details"))
            .flex()
            .items_center()
            .gap_1()
            .mr(px(-6.))
            .px_1p5()
            .py_0p5()
            .rounded_md()
            .text_xs()
            .text_color(theme.muted)
            .cursor_pointer()
            .hover(|more| more.bg(theme.selection))
            .child(chat.details)
            .child(
                svg()
                    .path(if opened.is_some() {
                        CHEVRON_UP_ICON
                    } else {
                        CHEVRON_ICON
                    })
                    .flex_none()
                    .size(px(12.))
                    .text_color(theme.muted),
            )
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.failure_open = match view.failure_open {
                    Some((at, _)) if at == n => None,
                    _ => Some((n, now(cx))),
                };
                cx.notify();
            }));
        let raw = opened.map(|at| {
            let elapsed = now(cx).saturating_duration_since(at);
            let progress = if MESSAGE_ENTER.moving(elapsed) {
                MESSAGE_ENTER.at(elapsed)
            } else {
                1.0
            };
            entering(
                div()
                    .pt_3()
                    .border_t_1()
                    .border_color(theme.line)
                    .child(self.output_box(
                        theme,
                        theme.canvas,
                        Place {
                            line: n,
                            name: "failure",
                        },
                        detail,
                        pen,
                        cx,
                    )),
                progress,
            )
        });
        card(theme, theme.danger_soft)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(
                        svg()
                            .path(ERROR_ICON)
                            .flex_none()
                            .size(px(ROW_ICON))
                            .text_color(theme.danger),
                    )
                    .child(chat.no_answer),
            )
            .child(div().child((chat.failure_reason)(failure)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(button(main, true, cx))
                    .children(quiet.map(|remedy| button(remedy, false, cx)))
                    .child(div().flex_1())
                    .child(toggle),
            )
            .children(raw)
    }
}
