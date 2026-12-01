//! Placeholders for what a list has not read yet.

use gpui::Animation;
use gpui::AnimationExt;
use gpui::ElementId;
use gpui::IntoElement;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use crate::window::motion::SKELETON;
use crate::window::theme::Theme;

pub(crate) struct Skeleton;

impl Skeleton {
    pub(crate) fn row(
        theme: &Theme,
        id: impl Into<ElementId>,
        bars: impl IntoIterator<Item = (f32, f32)>,
    ) -> impl IntoElement {
        let bubble = theme.bubble;
        div()
            .debug_selector(|| String::from("skeleton"))
            .flex()
            .items_center()
            .gap_2()
            .h(px(16.))
            .children(bars.into_iter().map(move |(width, height)| {
                div()
                    .flex_none()
                    .w(px(width))
                    .h(px(height))
                    .rounded_md()
                    .bg(bubble)
            }))
            .with_animation(
                id,
                Animation::new(SKELETON.duration)
                    .repeat()
                    .with_easing(|t| SKELETON.curve.ease(t)),
                |row, t| row.opacity(0.45 + 0.45 * pulse(t)),
            )
    }
}

fn pulse(t: f32) -> f32 {
    1. - (2. * t - 1.).abs()
}
