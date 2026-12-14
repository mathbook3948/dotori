//! Placeholders for what the window has not read yet: a list, or one value read in the
//! background, such as the name a model goes by.

use gpui::Animation;
use gpui::AnimationExt;
use gpui::Div;
use gpui::ElementId;
use gpui::IntoElement;
use gpui::Rgba;
use gpui::div;
use gpui::prelude::*;

use crate::window::motion::SKELETON;
use crate::window::theme::Theme;
use crate::window::zoom::pt;

/// A value the window reads off its drawing thread: still being read, or known. While it is
/// read, the place it will take shows a skeleton, never a stand-in such as the raw value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Awaited<T> {
    Reading,
    Known(T),
}

impl<T> From<T> for Awaited<T> {
    fn from(known: T) -> Self {
        Self::Known(known)
    }
}

impl<T> Awaited<T> {
    pub(crate) fn map<U>(self, change: impl FnOnce(T) -> U) -> Awaited<U> {
        match self {
            Self::Reading => Awaited::Reading,
            Self::Known(known) => Awaited::Known(change(known)),
        }
    }

    pub(crate) const fn as_ref(&self) -> Awaited<&T> {
        match self {
            Self::Reading => Awaited::Reading,
            Self::Known(known) => Awaited::Known(known),
        }
    }

    pub(crate) fn known(self) -> Option<T> {
        match self {
            Self::Reading => None,
            Self::Known(known) => Some(known),
        }
    }
}

pub(crate) struct Skeleton;

impl Skeleton {
    /// One bar standing in for a line of words that is still being read. It takes the height
    /// of a line in the text size around it, so the words that come in its place move nothing.
    pub(crate) fn words(theme: &Theme, id: impl Into<ElementId>, width: f32) -> impl IntoElement {
        breathing(
            id,
            div()
                .debug_selector(|| String::from("skeleton"))
                .flex()
                .items_center()
                .child(div().flex_none().w_0().invisible().child(" "))
                .child(bar(theme.bubble, width, WORDS)),
        )
    }

    pub(crate) fn row(
        theme: &Theme,
        id: impl Into<ElementId>,
        bars: impl IntoIterator<Item = (f32, f32)>,
    ) -> impl IntoElement {
        let fill = theme.bubble;
        breathing(
            id,
            div()
                .debug_selector(|| String::from("skeleton"))
                .flex()
                .items_center()
                .gap_2()
                .h(pt(16.))
                .children(
                    bars.into_iter()
                        .map(move |(width, height)| bar(fill, width, height)),
                ),
        )
    }
}

const WORDS: f32 = 10.;

fn bar(fill: Rgba, width: f32, height: f32) -> Div {
    div()
        .flex_none()
        .w(pt(width))
        .h(pt(height))
        .rounded_md()
        .bg(fill)
}

/// Breathes `shape` the way every skeleton does, for a placeholder that is not a bar, such as
/// an empty tile where a picture will go.
pub(crate) fn breathing(id: impl Into<ElementId>, shape: Div) -> impl IntoElement {
    shape.with_animation(
        id,
        Animation::new(SKELETON.duration)
            .repeat()
            .with_easing(|t| SKELETON.curve.ease(t)),
        |shape, t| shape.opacity(0.45 + 0.45 * pulse(t)),
    )
}

fn pulse(t: f32) -> f32 {
    1. - (2. * t - 1.).abs()
}
