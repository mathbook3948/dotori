//! The groups of a settings section: cards whose rows each hold one setting, its label in a column
//! `size.label` wide on the left and what the owner fills in or picks on the right, so a section
//! reads as one column of labels beside one of controls however wide the pane is.

use gpui::Div;
use gpui::FontWeight;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use crate::window::theme::Theme;
use crate::window::tokens::GROUP_INSET;
use crate::window::tokens::GROUP_RADIUS;
use crate::window::tokens::LABEL;
use crate::window::tokens::PAGE;

/// The line height of the settings window's text.
pub(super) const LINE: f32 = 21.;
/// The space above and below a settings field's text.
pub(super) const FIELD_PADDING: f32 = 8.;

const FIELD_HEIGHT: f32 = LINE + 2. * FIELD_PADDING;

/// A form row for a field: `label` on the left, on the line of the field's text, with the field
/// and any line under it on the right.
pub(super) fn row(label: impl IntoElement, field: impl IntoElement) -> Div {
    div()
        .flex()
        .items_start()
        .gap_5()
        .child(name(label).pt_2())
        .child(div().flex_1().min_w_0().child(field))
}

/// A form row for a control that keeps its own size, such as a switch or a choice track: `label`
/// on the left, centered on the control.
pub(super) fn row_beside(label: impl IntoElement, control: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .min_h(px(FIELD_HEIGHT))
        .gap_5()
        .child(name(label))
        .child(div().flex_1().min_w_0().flex().justify_end().child(control))
}

fn name(label: impl IntoElement) -> Div {
    div()
        .w(px(LABEL))
        .flex_none()
        .font_weight(FontWeight::MEDIUM)
        .child(label)
}

/// The room between two groups of a settings page.
pub(super) const GROUP_GAP: f32 = 24.;

/// Draws `block` as a part of a group card: the card's top edge when `opens` and its bottom edge
/// when `closes`, so parts that follow each other join into one card.
pub(super) fn group(theme: &Theme, block: Div, opens: bool, closes: bool) -> Div {
    block
        .bg(theme.raised)
        .border_color(theme.line)
        .border_l_1()
        .border_r_1()
        .px(px(GROUP_INSET))
        .when(opens, |block| {
            block
                .border_t_1()
                .rounded_tl(px(GROUP_RADIUS))
                .rounded_tr(px(GROUP_RADIUS))
                .pt(px(GROUP_INSET))
        })
        .when(closes, |block| {
            block
                .border_b_1()
                .rounded_bl(px(GROUP_RADIUS))
                .rounded_br(px(GROUP_RADIUS))
                .pb(px(GROUP_INSET))
        })
}

/// The line between two parts that share a group card.
pub(super) fn seam(theme: &Theme) -> Div {
    div()
        .w_full()
        .max_w(px(PAGE))
        .bg(theme.raised)
        .border_color(theme.line)
        .border_l_1()
        .border_r_1()
        .px(px(GROUP_INSET))
        .py_4()
        .child(div().h(px(1.)).bg(theme.line))
}

/// A row for a control that keeps its own size, with a line under `label` that says what the
/// setting does: the words take the room the control leaves.
pub(super) fn row_about(
    theme: &Theme,
    label: impl IntoElement,
    about: impl IntoElement,
    control: impl IntoElement,
) -> Div {
    div()
        .flex()
        .items_center()
        .min_h(px(FIELD_HEIGHT))
        .gap_5()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(div().font_weight(FontWeight::MEDIUM).child(label))
                .child(div().text_xs().text_color(theme.muted).child(about)),
        )
        .child(div().flex_none().child(control))
}

/// Rows of one group card, each one setting, split by the card's lines.
pub(super) fn rows(theme: &Theme, rows: impl IntoIterator<Item = Div>) -> Div {
    let mut list = div().flex().flex_col();
    for (n, row) in rows.into_iter().enumerate() {
        if n > 0 {
            list = list.child(div().my_4().h(px(1.)).bg(theme.line));
        }
        list = list.child(row);
    }
    list
}

/// The look of a group card on its own: the fill and line every group of a settings page has.
pub(super) fn card(theme: &Theme) -> Div {
    div()
        .rounded(px(GROUP_RADIUS))
        .bg(theme.raised)
        .border_1()
        .border_color(theme.line)
}

/// A group card that holds `rows` with the card's room around them.
pub(super) fn filled(theme: &Theme, rows: impl IntoElement) -> Div {
    card(theme).p(px(GROUP_INSET)).child(rows)
}

/// A group under its name: `title` and what the group is for above the card, on the left, and
/// `action` for the whole group at the right of them.
pub(super) fn titled(
    theme: &Theme,
    title: impl IntoElement,
    about: Option<impl IntoElement>,
    action: Option<impl IntoElement>,
    body: impl IntoElement,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_end()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .children(
                            about.map(|about| div().text_xs().text_color(theme.muted).child(about)),
                        ),
                )
                .children(action.map(|action| div().flex_none().child(action))),
        )
        .child(body)
}

/// A group card that says its list has nothing in it yet.
pub(super) fn empty(theme: &Theme, words: impl IntoElement) -> Div {
    card(theme)
        .py_6()
        .flex()
        .justify_center()
        .text_sm()
        .text_color(theme.muted)
        .child(words)
}
