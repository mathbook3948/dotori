//! How things sit on a window: cards and raised controls are the `surface` color with a soft
//! shadow under them and no border, and the main button is the text color filled in, so it reads
//! as the one thing to press.

use gpui::BoxShadow;
use gpui::Div;
use gpui::Hsla;
use gpui::IntoElement;
use gpui::ParentElement;
use gpui::Rgba;
use gpui::Styled;
use gpui::Window;
use gpui::div;
use gpui::point;
use gpui::prelude::FluentBuilder;
use gpui::px;

use crate::window::theme::Theme;

fn shade(a: f32) -> Hsla {
    Rgba {
        r: 0.16,
        g: 0.12,
        b: 0.08,
        a,
    }
    .into()
}

fn soft(theme: &Theme, lift: f32) -> Vec<BoxShadow> {
    let (near, far) = if theme.is_dark() {
        (0.35, 0.25)
    } else {
        (0.05, 0.05)
    };
    vec![
        BoxShadow {
            color: shade(near),
            offset: point(px(0.), px(1.)),
            blur_radius: px(2.),
            spread_radius: px(0.),
            inset: false,
        },
        BoxShadow {
            color: shade(far),
            offset: point(px(0.), px(4. * lift)),
            blur_radius: px(14. * lift),
            spread_radius: px(0.),
            inset: false,
        },
    ]
}

/// The look of something placed on the canvas.
pub(crate) trait SurfaceExt: Styled + Sized {
    /// A card or a field: the surface with a soft shadow and, in the dark, a faint light edge
    /// along its top.
    fn card(self, theme: &Theme) -> Self {
        self.bg(theme.surface)
            .border_t_1()
            .border_color(theme.rim)
            .shadow(soft(theme, 1.))
    }

    /// A control raised a little above what holds it, such as the chosen segment of a switch.
    fn raised(self, theme: &Theme) -> Self {
        self.bg(theme.surface).shadow(soft(theme, 0.4))
    }

    /// The shadow of a card on a fill that carries a meaning, such as a card waiting on the owner.
    fn lifted(self, theme: &Theme) -> Self {
        self.shadow(soft(theme, 1.))
    }

    /// A row the owner drags, floating over the list it came from: a fill that stands out from
    /// the list, with the shadow of a card.
    fn dragged(self, theme: &Theme) -> Self {
        self.bg(theme.bubble).shadow(soft(theme, 1.))
    }

    /// The main button: the text color filled in, with the canvas color for its words.
    fn main_button(self, theme: &Theme) -> Self {
        self.bg(theme.text).text_color(theme.canvas)
    }
}

impl<E: Styled> SurfaceExt for E {}

/// The width of a line that covers whole pixels of the display, about one point wide. A line a
/// point wide on a 150% display falls on half pixels, and GPUI then draws one side thicker.
pub(crate) fn hairline(window: &Window) -> f32 {
    let scale = window.scale_factor();
    scale.round().max(1.) / scale
}

/// The line a frame draws around what it holds. Holding the focus is not among them: a field's
/// caret already shows where the keys go.
#[derive(Clone, Copy)]
pub(crate) enum Outline {
    /// No line. The frame is clear and keeps its place.
    Clear,
    /// `danger`, around a field the owner must fix.
    Fix,
    /// `primary`, around a picker whose menu is open.
    Open,
}

impl Outline {
    /// The line of a field, which shows only while the owner must fix it.
    pub(crate) fn of_field(alarm: bool) -> Self {
        if alarm { Self::Fix } else { Self::Clear }
    }
}

/// `inner`, whose corners are `radius`, framed by `outline` `width` wide.
pub(crate) fn framed(
    theme: &Theme,
    outline: Outline,
    radius: f32,
    width: f32,
    inner: impl IntoElement,
) -> Div {
    let color: Option<Hsla> = match outline {
        Outline::Clear => None,
        Outline::Fix => Some(theme.danger.into()),
        Outline::Open => Some(theme.primary.into()),
    };
    div()
        .p(px(width))
        .rounded(px(radius) + px(width))
        .when_some(color, |frame, color| frame.bg(color))
        .child(inner)
}
