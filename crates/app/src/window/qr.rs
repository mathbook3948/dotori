//! A link code drawn as a QR code, so a phone's camera takes it instead of a paste.

use gpui::Bounds;
use gpui::Rgba;
use gpui::div;
use gpui::fill;
use gpui::point;
use gpui::prelude::*;
use gpui::px;
use gpui::size;
use qrcode::Color;
use qrcode::EcLevel;
use qrcode::QrCode;

use crate::window::theme::Theme;
use crate::window::tokens::QR;

const QUIET: usize = 4;

/// The modules of a QR code, row by row, `true` where a module is dark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Modules {
    pub(crate) width: usize,
    pub(crate) dark: Vec<bool>,
}

impl Modules {
    pub(crate) fn of(text: &str) -> Option<Self> {
        let code = QrCode::with_error_correction_level(text.as_bytes(), EcLevel::M).ok()?;
        Some(Self {
            width: code.width(),
            dark: code
                .to_colors()
                .into_iter()
                .map(|color| color == Color::Dark)
                .collect(),
        })
    }

    pub(crate) fn is_dark(&self, x: usize, y: usize) -> bool {
        self.dark.get(y * self.width + x).copied().unwrap_or(false)
    }
}

/// The colors a camera reads in either look: the darker of `text` and `canvas` for the modules
/// and the other for the tile.
pub(crate) fn inks(theme: &Theme) -> (Rgba, Rgba) {
    if luminance(theme.text) <= luminance(theme.canvas) {
        (theme.text, theme.canvas)
    } else {
        (theme.canvas, theme.text)
    }
}

fn luminance(color: Rgba) -> f32 {
    0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b
}

const LEAST_SIDE: f32 = 2.;

/// The whole pixels one module takes so the code and its quiet zone fit in `size.qr`, or `None`
/// when that is too small for a camera to tell the modules apart.
pub(crate) fn module_side(width: usize) -> Option<f32> {
    let side = (QR / (width + 2 * QUIET) as f32).floor();
    (side >= LEAST_SIDE).then_some(side)
}

pub(crate) fn picture(theme: &Theme, text: &str) -> Option<gpui::Div> {
    let modules = Modules::of(text)?;
    let (ink, paper) = inks(theme);
    let side = module_side(modules.width)?;
    let drawn = side * (modules.width + 2 * QUIET) as f32;
    Some(
        div()
            .debug_selector(|| "invite-qr".to_owned())
            .size(px(QR))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .bg(paper)
            .child(
                gpui::canvas(
                    |_, _, _| {},
                    move |bounds, (), window, _| {
                        let origin = bounds.origin;
                        for y in 0..modules.width {
                            for x in 0..modules.width {
                                if modules.is_dark(x, y) {
                                    window.paint_quad(fill(
                                        Bounds {
                                            origin: point(
                                                origin.x + px(side * (x + QUIET) as f32),
                                                origin.y + px(side * (y + QUIET) as f32),
                                            ),
                                            size: size(px(side), px(side)),
                                        },
                                        ink,
                                    ));
                                }
                            }
                        }
                    },
                )
                .size(px(drawn)),
            ),
    )
}

#[cfg(test)]
#[path = "qr.test.rs"]
mod tests;
