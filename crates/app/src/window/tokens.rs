//! The tokens of DESIGN.md that are not theme colors: the sizes of the windows and the pictures,
//! and the colors of the greeting's features. A test reads
//! DESIGN.md, so a change there fails until it is made here too.

use gpui::Rgba;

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
/// `size.find`: the widest the search card over the conversation grows.
pub(crate) const FIND: f32 = 600.;
/// `size.choice`: the width of one choice in a choice track whose labels all fit in it.
pub(crate) const CHOICE: f32 = 136.;
/// `size.picker`: a picker that keeps its own size at the end of a settings row.
pub(crate) const PICKER: f32 = 280.;
/// `size.label`: the column of a settings form's labels.
pub(crate) const LABEL: f32 = 160.;
/// `size.greet-text`: the column of the greeting on the left of the first screen.
pub(crate) const GREET_TEXT: f32 = 380.;
/// `size.sidebar`: the width of the settings window's list of sections.
pub(crate) const SIDEBAR: f32 = 220.;
/// `size.drawer`: the width of the chat window's drawer.
pub(crate) const DRAWER: f32 = 260.;
pub(crate) const KEPT: f32 = 960.;
pub(crate) const SEARCH: f32 = 180.;
pub(crate) const MARK_SIDE: f32 = 32.;
pub(crate) const ROW_BUTTON: f32 = 30.;
pub(crate) const SWITCH_WIDTH: f32 = 40.;
pub(crate) const SWITCH_HEIGHT: f32 = 22.;
/// `size.settings`: the widest the settings grow, their list of sections and their pane as one
/// group centered in the window.
pub(crate) const SETTINGS: f32 = 1200.;
/// `size.tooltip`: the widest a tooltip grows before its words wrap.
pub(crate) const TOOLTIP: f32 = 320.;
/// `size.picture`: the assistant's picture where a window shows it large.
pub(crate) const PICTURE: f32 = 56.;
/// `size.greeting`: the assistant's picture in the greeting.
pub(crate) const GREETING: f32 = 72.;
/// `size.about`: the character on the about page.
pub(crate) const ABOUT: f32 = 96.;
/// `size.avatar`: the assistant's picture in the name and theme step.
pub(crate) const AVATAR: f32 = 60.;
/// `size.swatch`: a character the owner can pick.
pub(crate) const SWATCH: f32 = 48.;
/// `size.bar`: the width of the bar beside a part that scrolls.
pub(crate) const BAR_WIDTH: f32 = 6.;
/// `size.bar-least`: the shortest a scroll bar's thumb gets, however long the part.
pub(crate) const BAR_LEAST: f32 = 32.;
/// `size.dot`: a paint the owner can pick.
pub(crate) const DOT: f32 = 22.;
/// `size.field-tall`: the least height of the field that holds the instructions.
pub(crate) const FIELD_TALL: f32 = 160.;
/// `size.attachment`: the side of a picture the owner sends, and the height of a file beside it.
pub(crate) const ATTACHMENT: f32 = 56.;
/// `size.attachment-file`: the width of a file the owner sends, its name cut to fit.
pub(crate) const ATTACHMENT_FILE: f32 = 200.;
/// `size.attachment-sent`: the height of a picture the assistant sends.
pub(crate) const ATTACHMENT_SENT: f32 = 200.;
/// `size.attachment-sent-wide`: the widest such a picture shows, its sides cut past that.
pub(crate) const ATTACHMENT_SENT_WIDE: f32 = 360.;
/// `size.qr`: the side of a link code drawn as a QR code.
pub(crate) const QR: f32 = 200.;
/// `size.qr-beside`: the least width of what stands beside a QR code; narrower, it goes under
/// the code.
pub(crate) const QR_BESIDE: f32 = 280.;
/// `size.quote`: the widest the line a message answers shows, its words cut past that.
pub(crate) const QUOTE: f32 = 280.;
/// `size.quote-lap`: how far the message that answers a line lies over that line's box.
pub(crate) const QUOTE_LAP: f32 = 12.;
/// `size.edge`: how far the conversation sits in from the sides of its column.
pub(crate) const EDGE: f32 = 20.;
/// `size.send`: the round buttons of the composer and over the conversation's end.
pub(crate) const SEND_SIDE: f32 = 34.;
/// `size.status`: the line under the composer that says what is wrong, empty while nothing is.
pub(crate) const STATUS_HEIGHT: f32 = 20.;
/// `size.button`: how wide and tall an icon button is.
pub(crate) const ICON_BUTTON_SIDE: f32 = 28.;
/// `size.button-icon`: how wide and tall the icon in an icon button is.
pub(crate) const ICON_BUTTON_ICON: f32 = 16.;
/// `size.button-small`: a small icon button, one that sits among a reply's words.
pub(crate) const SMALL_BUTTON_SIDE: f32 = 20.;
/// `size.button-small-icon`: the icon in a small icon button.
pub(crate) const SMALL_BUTTON_ICON: f32 = 14.;
/// `size.menu`: the width of a menu that opens at the pointer or under a button.
pub(crate) const MENU_WIDTH: f32 = 160.;
/// `size.menu-row`: the height of such a menu's rows.
pub(crate) const MENU_ROW: f32 = 32.;
/// `size.channel`: the height of a channel's row in the drawer.
pub(crate) const CHANNEL_ROW: f32 = 34.;
/// `size.channel-button`: a button at the end of a channel's row or of the channels' heading.
pub(crate) const CHANNEL_BUTTON: f32 = 22.;
/// `size.channel-icon`: an icon in the drawer.
pub(crate) const CHANNEL_ICON: f32 = 13.;
/// `spacing.turn`: the room under each turn of the conversation, where its time shows.
pub(crate) const TURN_SPACE: f32 = 36.;
/// `rounded.composer`: the corners of the chat window's composer, which keep their shape however
/// many lines it grows to.
pub(crate) const COMPOSER_RADIUS: f32 = 23.5;
/// `spacing.ring`: how wide the ring is around a control the keys brought the focus to.
pub(crate) const RING: f32 = 2.;
/// `rounded.field`: the corners of a field.
pub(crate) const FIELD_RADIUS: f32 = 14.;
/// `rounded.xl`: the corners of a message in the conversation and of the line it answers.
pub(crate) const MESSAGE_RADIUS: f32 = 16.;
/// `rounded.lg`: the corners of a group card in the settings.
pub(crate) const GROUP_RADIUS: f32 = 12.;
/// `spacing.xl`: how far a group card's rows sit in from its edges.
pub(crate) const GROUP_INSET: f32 = 20.;
/// `spacing.group`: the room between two groups of a settings page.
pub(crate) const GROUP_GAP: f32 = 32.;
/// `rounded.md`: the corners of a button or a field inside a card, and of the ring around a
/// control the keys reached that has no corners of its own.
pub(crate) const MD_RADIUS: f32 = 8.;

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

#[cfg(test)]
#[path = "tokens.test.rs"]
mod tests;
