//! A link code as the modules of a QR code, so a phone's camera takes it instead of a paste.

use std::fmt::Write as _;

use qrcode::Color;
use qrcode::EcLevel;
use qrcode::QrCode;

/// The empty modules around a code that a camera needs to find it.
pub(crate) const QUIET: usize = 4;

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

    /// The dark modules as the path of an SVG picture whose sides are [`Self::whole`] long.
    pub(crate) fn drawn(&self) -> String {
        let mut path = String::new();
        for y in 0..self.width {
            for x in 0..self.width {
                if self.is_dark(x, y) {
                    let _ = write!(path, "M{} {}h1v1h-1z", x + QUIET, y + QUIET);
                }
            }
        }
        path
    }

    /// How many modules a side takes with its quiet zone.
    pub(crate) fn whole(&self) -> usize {
        self.width + 2 * QUIET
    }
}
