//! The top of the conversation: the assistant's picture and name over a fading cover, acting as the
//! trigger for the topic switcher dropdown.

use gpui::ClickEvent;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::FontWeight;
use gpui::Hsla;
use gpui::MouseButton;
use gpui::div;
use gpui::linear_color_stop;
use gpui::linear_gradient;
use gpui::prelude::*;
use gpui::px;

use crate::identity;
use crate::window::focus::TabStopExt;
use crate::window::head::Head;
use crate::window::line::line;
use crate::window::theme::Theme;
use crate::window::tokens::COLUMN;
use crate::window::tokens::PICTURE;

use super::ChatView;
use super::EDGE;
use super::HEAD;
use super::HEAD_TOP;
use super::NAME_LINE;
use super::NAME_OVER;
use super::NAME_PAD;
use super::TURN_SPACE;

const UNREAD_DOT: f32 = 8.;

pub(super) fn cover(canvas: Hsla) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .flex()
        .flex_col()
        .child(
            div()
                .debug_selector(|| String::from("cover"))
                .h(px(HEAD))
                .bg(canvas),
        )
        .child(div().h(px(TURN_SPACE)).bg(linear_gradient(
            180.,
            linear_color_stop(canvas, 0.),
            linear_color_stop(canvas.opacity(0.), 1.),
        )))
}

pub(super) fn head(
    picture: Entity<Head>,
    topic: Option<&str>,
    unread: bool,
    theme: &Theme,
    cx: &mut Context<ChatView>,
) -> Div {
    let avatar = div()
        .relative()
        .size(px(PICTURE))
        .child(picture)
        .when(unread, |avatar| {
            avatar.child(
                div()
                    .debug_selector(|| String::from("topic-unread"))
                    .absolute()
                    .top_0()
                    .right_0()
                    .size(px(UNREAD_DOT))
                    .rounded_full()
                    .bg(theme.primary),
            )
        });
    div()
        .debug_selector(|| String::from("head"))
        .absolute()
        .top(px(HEAD_TOP))
        .left_0()
        .right_0()
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .id("topic-toggle")
                .debug_selector(|| String::from("topic-toggle"))
                .occlude()
                .flex()
                .flex_col()
                .items_center()
                .cursor_pointer()
                .child(avatar)
                .child(name_pill(topic, theme))
                .in_tab_order(theme)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                    view.toggle_topic_menu(window, cx);
                })),
        )
}

fn name_pill(topic: Option<&str>, theme: &Theme) -> Div {
    div()
        .debug_selector(|| String::from("head-name"))
        .mt(px(-NAME_OVER))
        .max_w(px(COLUMN - 2. * EDGE))
        .py(px(NAME_PAD.0))
        .px(px(NAME_PAD.1))
        .rounded_full()
        .bg(theme.bubble)
        .hover(|pill| pill.bg(theme.selection))
        .flex()
        .items_center()
        .gap_1p5()
        .text_size(px(13.))
        .line_height(px(NAME_LINE))
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(line(identity::name())),
        )
        .when_some(topic, |pill, name| {
            pill.child(
                div()
                    .min_w_0()
                    .font_weight(FontWeight::NORMAL)
                    .text_color(theme.muted)
                    .child(line(name.to_owned())),
            )
        })
}
