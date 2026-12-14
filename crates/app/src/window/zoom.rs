//! How large the windows draw. Every length in the window code is in points, the unit
//! DESIGN.md gives its sizes in, and `pt` turns points into pixels at the zoom the screen asks
//! for, so a large screen shows every part larger at once.

use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;

use gpui::App;
use gpui::Pixels;
use gpui::px;

use crate::window::tokens::WIDE_SCREEN;
use crate::window::tokens::WIDE_ZOOM;

const POINTS_PER_REM: f32 = 16.;

static ZOOM: AtomicU32 = AtomicU32::new(f32::to_bits(1.));

/// The zoom the windows draw at.
pub(crate) fn zoom() -> f32 {
    f32::from_bits(ZOOM.load(Ordering::Relaxed))
}

fn set(zoom: f32) {
    ZOOM.store(zoom.to_bits(), Ordering::Relaxed);
}

/// The zoom for a main screen `width` points wide: `zoom.wide` on a screen at least
/// `size.wide-screen` wide, where parts at their own size leave most of a whole window empty,
/// and none elsewhere.
pub(crate) fn of_screen(width: Option<f32>) -> f32 {
    match width {
        Some(width) if width >= WIDE_SCREEN => WIDE_ZOOM,
        _ => 1.,
    }
}

/// Picks the zoom for the main screen, before any window opens.
pub(crate) fn choose(cx: &App) {
    set(of_screen(
        cx.primary_display()
            .map(|screen| f32::from(screen.bounds().size.width)),
    ));
}

/// The rem of a window at the zoom, so GPUI's own sizes, such as `text_sm`, grow with the rest.
pub(crate) fn rem() -> Pixels {
    pt(POINTS_PER_REM)
}

/// A length of `points`, in pixels at the windows' zoom.
pub(crate) fn pt(points: f32) -> Pixels {
    px(points * zoom())
}

#[cfg(test)]
#[path = "zoom.test.rs"]
mod tests;
