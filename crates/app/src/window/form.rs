//! A row of a settings form: its label in a column `size.label` wide on the left and what the owner
//! fills in or picks on the right, so a form reads as one column of labels beside one of controls
//! however wide the pane is.

use gpui::Div;
use gpui::FontWeight;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use crate::window::tokens::LABEL;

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
        .child(div().flex_1().min_w_0().flex().child(control))
}

fn name(label: impl IntoElement) -> Div {
    div()
        .w(px(LABEL))
        .flex_none()
        .font_weight(FontWeight::MEDIUM)
        .child(label)
}
