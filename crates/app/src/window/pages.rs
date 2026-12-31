//! What the pages the chat window turns to share: the way back to the conversation, the name of
//! the open page with what it is for, and the search field of a page that lists things. The
//! settings put the way back above their list of sections.

use gpui::Action;
use gpui::App;
use gpui::Div;
use gpui::Entity;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::MouseButton;
use gpui::Stateful;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use crate::query::Query;
use crate::window::icons::BACK_ICON;
use crate::window::icons::SEARCH_ICON;
use crate::window::input::TextInput;
use crate::window::parts::prose;
use crate::window::surface::Outline;
use crate::window::surface::framed;
use crate::window::surface::hairline;
use crate::window::theme::Theme;
use crate::window::tokens::FIELD_RADIUS;
use crate::window::tokens::ICON_BUTTON_ICON;
use crate::window::tokens::ICON_BUTTON_SIDE;
use crate::window::tokens::SEARCH;
use crate::words::words;

/// How far a page's words sit from the edges of its pane.
pub(crate) const PANE_EDGE: f32 = 40.;
/// `spacing.xl`: how far a pane sits from the window's right and bottom edges, so it reads as a
/// card beside its list of sections.
pub(crate) const PANE_GAP: f32 = 20.;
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

/// A row of a list of sections at the left of a page: `icon`, `label`, filled in when it
/// is the `chosen` one. The caller says what a click does.
pub(crate) fn nav_item(
    theme: &Theme,
    id: &'static str,
    icon: &'static str,
    label: impl IntoElement,
    chosen: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .h(px(38.))
        .px_3()
        .rounded_md()
        .cursor_pointer()
        .when(chosen, |item| {
            item.bg(theme.bubble).font_weight(FontWeight::SEMIBOLD)
        })
        .when(!chosen, |item| item.hover(|item| item.bg(theme.bubble)))
        .child(
            svg()
                .path(icon)
                .flex_none()
                .size(px(17.))
                .text_color(if chosen { theme.text } else { theme.muted }),
        )
        .child(label)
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

/// The one-line search field of a page that lists things. Only a page's head draws it, through
/// [`searched`], so it stays put while the list under it scrolls.
pub(crate) struct SearchField(Div);

/// A search field with a magnifying glass that types into `input`.
pub(crate) fn search_field(
    theme: &Theme,
    window: &Window,
    cx: &App,
    input: &Entity<TextInput>,
) -> SearchField {
    let focus = input.focus_handle(cx);
    let width = hairline(window);
    SearchField(framed(
        theme,
        Outline::Clear,
        FIELD_RADIUS - width,
        width,
        div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_1p5()
            .rounded(px(FIELD_RADIUS) - px(width))
            .bg(theme.canvas)
            .text_size(px(13.))
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx);
                cx.stop_propagation();
            })
            .child(
                svg()
                    .path(SEARCH_ICON)
                    .size(px(15.))
                    .text_color(theme.muted),
            )
            .child(div().flex_1().min_w_0().child(input.clone())),
    ))
}

impl SearchField {
    /// Runs `listener` when the owner sends `A` from the field, such as pressing Enter.
    pub(crate) fn on<A: Action>(
        self,
        listener: impl Fn(&A, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self(self.0.on_action(listener))
    }
}

/// The field and `action`, such as a close button, on one line at the right of a page's name.
pub(crate) fn beside(search: SearchField, action: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .child(
            div()
                .debug_selector(|| "page-search".to_owned())
                .w(px(SEARCH))
                .child(search.0),
        )
        .child(action)
}

/// Whether every word of `query` shows up in one of `texts`, letter case aside, so "coupang
/// minji" finds the Coupang account whose id is minji. A query of no words finds everything.
pub(crate) fn finds(query: &str, texts: &[&str]) -> bool {
    Query::of(query).finds(texts)
}

/// Puts `search` at the foot of a page's `head`, so the field stays where it is while the list
/// it searches scrolls under it. The list is cut off `spacing.md` under the field, and before it
/// scrolls it starts `spacing.group` under it, with the scrolling part's own top room.
pub(crate) fn searched(head: Div, search: SearchField) -> Div {
    head.pb_3().child(
        div()
            .debug_selector(|| "page-search".to_owned())
            .pt_3()
            .child(search.0),
    )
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

#[cfg(test)]
#[path = "pages.test.rs"]
mod tests;
