//! The tokens of DESIGN.md that are not theme colors: the sizes of the windows and the pictures,
//! the fill of the picture tile and the colors of the greeting's features. A test reads
//! DESIGN.md, so a change there fails until it is made here too.

use gpui::Rgba;

use crate::window::theme::Theme;
use crate::window::theme::hex;

/// `size.window`: the width and height every window opens at.
pub(crate) const WINDOW: (f32, f32) = (880., 640.);
/// `size.window-min`: the smallest the chat window shrinks to.
pub(crate) const WINDOW_MIN: (f32, f32) = (720., 480.);
/// `size.column`: the widest the conversation and the composer grow in the chat window.
pub(crate) const COLUMN: f32 = 720.;
/// `size.page`: the widest a settings section grows, centered in its pane.
pub(crate) const PAGE: f32 = 760.;
/// `size.walk`: the widest an onboarding step grows, and the greeting's column.
pub(crate) const WALK: f32 = 560.;
/// `size.form`: the widest a card that asks the owner to fill something in grows.
pub(crate) const FORM: f32 = 420.;
/// `size.choice`: the least width of one choice in a choice track that has the room.
pub(crate) const CHOICE: f32 = 136.;
/// `size.picker`: a picker that keeps its own size at the end of a settings row.
pub(crate) const PICKER: f32 = 280.;
/// `size.label`: the column of a settings form's labels.
pub(crate) const LABEL: f32 = 160.;
/// `size.greet-text`: the column of the greeting on the left of the first screen.
pub(crate) const GREET_TEXT: f32 = 380.;
/// `size.sidebar`: the width of the settings window's list of sections and of the chat window's
/// side panel.
pub(crate) const SIDEBAR: f32 = 220.;
/// `size.tooltip`: the widest a tooltip grows before its words wrap.
pub(crate) const TOOLTIP: f32 = 320.;
/// `size.picture`: the assistant's picture where a window shows it large.
pub(crate) const PICTURE: f32 = 56.;
/// `size.tile`: the picture tile of the greeting.
pub(crate) const TILE: f32 = 72.;
/// `size.avatar`: the picture tile of the name and theme step.
pub(crate) const AVATAR: f32 = 60.;
/// `size.field-tall`: the least height of the field that holds the instructions.
pub(crate) const FIELD_TALL: f32 = 96.;
/// `size.attachment`: the side of a picture the owner sends, and the height of a file beside it.
pub(crate) const ATTACHMENT: f32 = 56.;
/// `size.attachment-file`: the width of a file the owner sends, its name cut to fit.
pub(crate) const ATTACHMENT_FILE: f32 = 200.;
/// `rounded.composer`: the corners of the chat window's composer, which keep their shape however
/// many lines it grows to.
pub(crate) const COMPOSER_RADIUS: f32 = 18.;
/// `spacing.ring`: how wide the ring is around a control the keys brought the focus to.
pub(crate) const RING: f32 = 2.;
/// `rounded.lg`: the corners of a group card in the settings.
pub(crate) const GROUP_RADIUS: f32 = 12.;
/// `spacing.xl`: how far a group card's rows sit in from its edges.
pub(crate) const GROUP_INSET: f32 = 20.;
/// `spacing.group`: the room between two groups of a settings page.
pub(crate) const GROUP_GAP: f32 = 32.;
/// `rounded.md`: the corners of the ring around a control the keys brought the focus to.
pub(crate) const RING_RADIUS: f32 = 8.;

/// `spacing.xs`: how much wider the faded tile at the top of the chat window is on each side than
/// the picture on it.
pub(crate) const FADED_EDGE: f32 = 4.;

/// `tile.fade`: how much of the faded tile's radius, from its edge in, fades into the canvas.
pub(crate) const FADE: f32 = 0.22;

/// `tile`: the fill of the picture tile in the light look and in the dark one.
pub(crate) const TILE_FILL: (Rgba, Rgba) = (hex(0xFCE8CCFF), hex(0x30241AFF));

/// `feature`: the tiles of what the greeting says dotori can do, and the icon drawn on them.
pub(crate) struct Feature {
    pub(crate) time: Rgba,
    pub(crate) web: Rgba,
    pub(crate) files: Rgba,
    pub(crate) icon: Rgba,
}

pub(crate) const FEATURE: Feature = Feature {
    time: hex(0xD07A22FF),
    web: hex(0x4C8DF6FF),
    files: hex(0x2E9E6CFF),
    icon: hex(0xFFFFFFFF),
};

impl Theme {
    /// The fill of the picture tile in this look.
    pub(crate) fn tile(&self) -> Rgba {
        if self.is_dark() {
            TILE_FILL.1
        } else {
            TILE_FILL.0
        }
    }
}

#[cfg(test)]
#[path = "tokens.test.rs"]
mod tests;
