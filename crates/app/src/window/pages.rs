//! What the pages the chat window turns to share: the way back to the conversation, and the
//! name of the open page with what it is for. The settings put the way back above their list of
//! sections, and a page without that list puts it as an arrow beside its name.

use gpui::Div;
use gpui::FontWeight;
use gpui::Stateful;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use crate::window::parts::BACK_ICON;
use crate::window::parts::prose;
use crate::window::theme::Theme;
use crate::words::words;

/// How far a page's words sit from the edges of its pane.
pub(crate) const PANE_EDGE: f32 = 40.;
/// How far a page's first part sits below its name.
pub(crate) const PANE_TOP: f32 = 20.;
const BACK_ARROW_SIDE: f32 = 28.;
const BACK_ARROW_GAP: f32 = 6.;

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

/// The arrow beside a page's name that returns to the conversation. The caller says what a click
/// does.
pub(crate) fn back_arrow(theme: &Theme) -> Stateful<Div> {
    div()
        .id("back-to-chat")
        .debug_selector(|| "back-to-chat".to_owned())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(BACK_ARROW_SIDE))
        .ml(px(-(BACK_ARROW_SIDE + BACK_ARROW_GAP)))
        .mr(px(BACK_ARROW_GAP))
        .rounded_md()
        .cursor_pointer()
        .hover(|arrow| arrow.bg(theme.bubble))
        .child(svg().path(BACK_ICON).size(px(17.)).text_color(theme.muted))
}

/// One `small` `muted` line that says what a page is for, under its name.
pub(crate) fn about_line(theme: &Theme, words: &str) -> Div {
    div()
        .text_size(px(13.))
        .line_height(px(18.))
        .text_color(theme.muted)
        .child(prose(words))
}

/// The name of the open page in `heading`, the way back in the margin at its left, what the page
/// is for under it, and an action for the whole page at the right of the name.
pub(crate) fn page_head(
    title: &str,
    back: Option<Stateful<Div>>,
    about: Option<Div>,
    action: Option<impl IntoElement>,
) -> Div {
    div()
        .debug_selector(|| "section-title".to_owned())
        .flex_none()
        .flex()
        .items_center()
        .gap_3()
        .px(px(PANE_EDGE))
        .pt(px(28.))
        .when(about.is_some(), |head| head.pb_2())
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .text_size(px(22.))
                        .line_height(px(30.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .children(back)
                        .child(title.to_owned()),
                )
                .children(about),
        )
        .children(action)
}
