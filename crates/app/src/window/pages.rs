//! What the pages the chat window turns to share: the way back to the conversation, and the
//! name of the open page with what it is for. The settings put the way back above their list of
//! sections.

use gpui::Div;
use gpui::FontWeight;
use gpui::Stateful;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use crate::window::parts::BACK_ICON;
use crate::window::parts::ICON_BUTTON_ICON;
use crate::window::parts::ICON_BUTTON_SIDE;
use crate::window::parts::prose;
use crate::window::theme::Theme;
use crate::words::words;

/// How far a page's words sit from the edges of its pane.
pub(crate) const PANE_EDGE: f32 = 40.;
/// How far a page's first part sits below its name.
pub(crate) const PANE_TOP: f32 = 20.;

/// The row that returns to the conversation. The caller says what a click does.
pub(crate) fn back_to_chat(theme: &Theme) -> Stateful<Div> {
    div()
        .id("back-to-chat")
        .debug_selector(|| "back-to-chat".to_owned())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .h(px(38.))
        .px_3()
        .rounded_md()
        .cursor_pointer()
        .hover(|item| item.bg(theme.bubble))
        .child(
            svg()
                .path(BACK_ICON)
                .flex_none()
                .size(px(17.))
                .text_color(theme.muted),
        )
        .child(words().chat.back)
}

/// One `small` `muted` line that says what a page is for, under its name.
pub(crate) fn about_line(theme: &Theme, words: &str) -> Div {
    div()
        .text_size(px(13.))
        .line_height(px(18.))
        .text_color(theme.muted)
        .child(prose(words))
}

/// The name of the open page in `heading`, an action for the whole page at the right of the
/// name, and what the page is for under it.
pub(crate) fn page_head(title: &str, about: Option<Div>, action: Option<impl IntoElement>) -> Div {
    head(None, title, about, action)
}

/// Sets an icon button left of a part's name so that its icon, not its hover square, lines up
/// with the page's edge.
pub(crate) fn tucked(button: impl IntoElement) -> Div {
    div()
        .ml(px(-(ICON_BUTTON_SIDE - ICON_BUTTON_ICON) / 2.))
        .child(button)
}

/// The head of a part of a page that has a way back to the page: `back` sits left of the part's
/// name, in the place the name has on the page itself, and `action` at the right of it.
pub(crate) fn back_head(
    back: impl IntoElement,
    title: &str,
    action: Option<impl IntoElement>,
) -> Div {
    head(Some(back.into_any_element()), title, None, action)
}

fn head(
    back: Option<gpui::AnyElement>,
    title: &str,
    about: Option<Div>,
    action: Option<impl IntoElement>,
) -> Div {
    div()
        .debug_selector(|| "section-title".to_owned())
        .flex_none()
        .flex()
        .flex_col()
        .gap_1()
        .px(px(PANE_EDGE))
        .pt(px(28.))
        .when(about.is_some(), |head| head.pb_2())
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .children(back)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(22.))
                        .line_height(px(30.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.to_owned()),
                )
                .children(action),
        )
        .children(about)
}
