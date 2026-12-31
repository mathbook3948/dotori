//! The first screen: a few asks and the assistant's replies arrive one at a time, then the
//! buttons to start or to join a PC.

use std::time::Duration;

use gpui::AnimationExt;
use gpui::Div;
use gpui::FontWeight;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::relative;
use gpui::svg;

use crate::window::focus::TabStopExt;
use crate::window::hug::Edge;
use crate::window::hug::hug;
use crate::window::icons::CLOCK_ICON;
use crate::window::icons::FOLDER_ICON;
use crate::window::icons::GLOBE_ICON;
use crate::window::motion::GREET;
use crate::window::motion::MESSAGE_ENTER;
use crate::window::parts::prose;
use crate::window::parts::thinking;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::tokens::FEATURE;
use crate::window::tokens::GREET_TEXT;
use crate::window::tokens::MESSAGE_RADIUS;
use crate::window::tokens::SETTINGS;
use crate::words::words;

use super::super::SettingsView;
use super::super::Step;
use super::CARD;
use super::arriving;

const GREET_FIRST: u64 = 400;
const GREET_EVERY: u64 = 1200;
const GREET_HEARD: u64 = 250;
const GREET_THINKS: u64 = 600;

impl SettingsView {
    pub(super) fn greeting(&self, theme: &Theme, cx: &mut gpui::Context<Self>) -> Div {
        let words = &words().onboarding;
        let talk = [
            (
                FEATURE.time,
                CLOCK_ICON,
                words.schedule_ask,
                words.greet_replies[0],
            ),
            (
                FEATURE.web,
                GLOBE_ICON,
                words.web_ask,
                words.greet_replies[1],
            ),
            (
                FEATURE.files,
                FOLDER_ICON,
                words.pc_ask,
                words.greet_replies[2],
            ),
        ];
        let mut said = Vec::new();
        for (n, (color, icon, ask, reply)) in talk.into_iter().enumerate() {
            let at = GREET_FIRST + GREET_EVERY * n as u64;
            let thinks = at + GREET_HEARD;
            let answers = thinks + GREET_THINKS;
            said.push(
                arriving(
                    ("greet-ask", n),
                    at,
                    div().flex().justify_end().child(
                        hug(
                            ("greet-ask-bubble", n),
                            ask,
                            Edge::End,
                            div()
                                .px_3p5()
                                .py_2()
                                .rounded(px(MESSAGE_RADIUS))
                                .bg(theme.bubble)
                                .child(prose(ask.trim_matches('"'))),
                        )
                        .max_w(relative(0.8)),
                    ),
                )
                .into_any_element(),
            );
            let dots = thinking(theme.muted, ("greet-breath", n));
            let mark = div()
                .absolute()
                .top_0()
                .left_0()
                .px_3p5()
                .py_2()
                .rounded(px(MESSAGE_RADIUS))
                .bg(theme.canvas)
                .child(dots)
                .with_animation(
                    ("greet-think", n),
                    MESSAGE_ENTER.between(
                        Duration::from_millis(thinks),
                        Duration::from_millis(answers),
                    ),
                    |thinking, shown| thinking.opacity(shown),
                );
            said.push(
                div()
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .child(arriving(
                        ("greet-face", n),
                        thinks,
                        div()
                            .mt(px(4.5))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(28.))
                            .rounded(px(8.))
                            .bg(color)
                            .child(svg().path(icon).size(px(15.)).text_color(FEATURE.icon)),
                    ))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .items_start()
                            .child(arriving(
                                ("greet-reply", n),
                                answers,
                                div().w_full().max_w(relative(0.85)).child(hug(
                                    ("greet-reply-bubble", n),
                                    reply,
                                    Edge::Start,
                                    div()
                                        .px_3p5()
                                        .py_2()
                                        .rounded(px(MESSAGE_RADIUS))
                                        .bg(theme.canvas)
                                        .child(prose(reply)),
                                )),
                            ))
                            .child(mark),
                    )
                    .into_any_element(),
            );
        }
        let start = div()
            .id("next")
            .debug_selector(|| "next".to_owned())
            .flex()
            .items_center()
            .justify_center()
            .w(px(220.))
            .h(px(48.))
            .rounded(px(CARD))
            .main_button(theme)
            .cursor_pointer()
            .hover(|start| start.opacity(0.9))
            .text_size(px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(Step::Welcome.action())
            .in_tab_order(theme)
            .on_click(cx.listener(Self::advance));
        let join = div()
            .id("join-pc")
            .debug_selector(|| "join-pc".to_owned())
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(theme.muted)
            .cursor_pointer()
            .child(words.join_existing)
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _, window, cx| view.open_join(window, cx)));
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .max_w(px(SETTINGS))
            .mx_auto()
            .flex()
            .child(
                div()
                    .flex_none()
                    .w(px(GREET_TEXT))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .pl(px(64.))
                    .pr(px(24.))
                    .child(div().child(self.greeting_picture.clone()).with_animation(
                        "greet-picture",
                        GREET.animation(),
                        |tile, shown| tile.opacity(shown).relative().top(px(-14. * (1. - shown))),
                    ))
                    .child(arriving(
                        "greet-hello",
                        140,
                        div()
                            .mt(px(28.))
                            .text_size(px(32.))
                            .line_height(px(42.))
                            .font_weight(FontWeight::BOLD)
                            .child(prose(&(words.hello)())),
                    ))
                    .child(arriving(
                        "greet-what",
                        220,
                        div()
                            .mt_3()
                            .flex()
                            .flex_col()
                            .text_size(px(15.))
                            .line_height(px(24.))
                            .text_color(theme.muted)
                            .child(words.ask_anything)
                            .child(words.on_it),
                    ))
                    .child(
                        div()
                            .mt(px(36.))
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap_4()
                            .child(start)
                            .child(join),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .my(px(56.))
                    .mr(px(40.))
                    .ml(px(24.))
                    .px_6()
                    .py(px(28.))
                    .gap(px(14.))
                    .rounded(px(20.))
                    .card(theme)
                    .children(said),
            )
    }
}
