//! The top of the conversation: the assistant's picture and name over a fading cover.

use gpui::Div;
use gpui::Entity;
use gpui::FontWeight;
use gpui::Hsla;
use gpui::Stateful;
use gpui::div;
use gpui::linear_color_stop;
use gpui::linear_gradient;
use gpui::prelude::*;
use gpui::px;

use crate::window::head::Head;
use crate::window::identity;
use crate::window::line::line;
use crate::window::theme::Theme;
use crate::window::tokens::COLUMN;

use super::EDGE;
use super::HEAD;
use super::HEAD_TOP;
use super::NAME_LINE;
use super::NAME_OVER;
use super::NAME_PAD;
use super::TURN_SPACE;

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

pub(super) fn head(picture: Entity<Head>, theme: &Theme, jobs: Option<Stateful<Div>>) -> Div {
    div()
        .debug_selector(|| String::from("head"))
        .absolute()
        .top(px(HEAD_TOP))
        .left_0()
        .right_0()
        .flex()
        .flex_col()
        .items_center()
        .child(picture)
        .child(match jobs {
            Some(jobs) => jobs.into_any_element(),
            None => name_pill(theme).into_any_element(),
        })
}

pub(super) fn name_pill(theme: &Theme) -> Div {
    div()
        .debug_selector(|| String::from("head-name"))
        .mt(px(-NAME_OVER))
        .max_w(px(COLUMN - 2. * EDGE))
        .py(px(NAME_PAD.0))
        .px(px(NAME_PAD.1))
        .rounded_full()
        .bg(theme.bubble)
        .text_size(px(13.))
        .line_height(px(NAME_LINE))
        .font_weight(FontWeight::SEMIBOLD)
        .flex()
        .items_center()
        .gap_1()
        .child(line(identity::name()))
}
