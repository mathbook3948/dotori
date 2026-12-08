//! A list of things that share the same facts, such as the linked sites in the vault, drawn as a
//! table on one card: a header row of column names, then a row for each thing, each opening with
//! its mark and name. Every list of that kind in the windows is drawn this way.

use std::path::PathBuf;

use gpui::AnyElement;
use gpui::Div;
use gpui::FontWeight;
use gpui::SharedString;
use gpui::Stateful;
use gpui::div;
use gpui::img;
use gpui::prelude::*;
use gpui::px;
use gpui::relative;
use gpui::svg;
use unicode_segmentation::UnicodeSegmentation;

use crate::window::line::line;
use crate::window::parts::TRASH_ICON;
use crate::window::parts::tip;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;

const MARK: f32 = 32.;
const BUTTON: f32 = 30.;
const BUTTON_ICON: f32 = 16.;

/// How wide a column is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Width {
    /// This share of the table's width.
    Share(f32),
    /// What the other columns leave.
    Rest,
}

/// A column: its name in the header row and its width.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Column {
    pub(crate) name: &'static str,
    pub(crate) width: Width,
}

/// What opens a row: the thing's own picture, or the first letter of its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    Picture(PathBuf),
    Letter(String),
}

impl Mark {
    /// The thing's picture when there is one, or else the first letter of `name`.
    pub(crate) fn picture_or_letter(picture: Option<PathBuf>, name: &str) -> Self {
        match picture {
            Some(path) => Self::Picture(path),
            None => Self::Letter(name.graphemes(true).next().unwrap_or("?").to_uppercase()),
        }
    }
}

/// A row: one cell for each column, and the button that removes the thing, which shows when the
/// pointer rests on the row.
pub(crate) struct Row {
    pub(crate) key: SharedString,
    pub(crate) cells: Vec<AnyElement>,
    pub(crate) remove: Option<Stateful<Div>>,
}

/// The table of `rows` under `columns`. Every row keeps room for a remove button at its end
/// when any row has one, so the columns line up.
pub(crate) fn table(theme: &Theme, columns: &[Column], rows: Vec<Row>) -> Div {
    let removable = rows.iter().any(|row| row.remove.is_some());
    let header = line_up(
        columns,
        columns.iter().map(|column| {
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted)
                .child(line(column.name))
                .into_any_element()
        }),
        removable.then(|| div().into_any_element()),
    )
    .py_2p5();
    let rows = rows.into_iter().map(|row| {
        let group = SharedString::from(format!("table-row-{}", row.key));
        let remove = row.remove.map(|button| {
            button
                .opacity(0.)
                .group_hover(group.clone(), |button| button.opacity(1.))
                .into_any_element()
        });
        line_up(
            columns,
            row.cells.into_iter(),
            removable.then(|| remove.unwrap_or_else(|| div().into_any_element())),
        )
        .group(group)
        .py_2p5()
        .border_t_1()
        .border_color(theme.line)
        .into_any_element()
    });
    div()
        .flex()
        .flex_col()
        .rounded_xl()
        .card(theme)
        .overflow_hidden()
        .child(header)
        .children(rows)
}

fn line_up(
    columns: &[Column],
    cells: impl Iterator<Item = AnyElement>,
    end: Option<AnyElement>,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap_4()
        .px_4()
        .children(columns.iter().zip(cells).map(|(column, cell)| {
            let slot = div().flex().items_center().min_w_0();
            match column.width {
                Width::Share(share) => slot.flex_none().w(relative(share)),
                Width::Rest => slot.flex_1(),
            }
            .child(cell)
        }))
        .children(end.map(|end| div().flex_none().w(px(BUTTON)).child(end)))
}

/// The cell that opens a row: the mark, the name on one line, and under it one `muted` line,
/// such as the address the thing lives at. Both lines take the cell's whole width.
pub(crate) fn named(theme: &Theme, mark: &Mark, name: &str, under: &str) -> AnyElement {
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap_3()
        .child(mark_tile(theme, mark))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(line(name.to_owned())),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted)
                        .child(line(under.to_owned())),
                ),
        )
        .into_any_element()
}

/// A cell of two lines: `top` in `text`, and under it `under` in `muted`, such as a fact about
/// the thing. Each stays on one line.
pub(crate) fn stacked(theme: &Theme, top: &str, under: &str) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .child(div().text_size(px(13.)).child(line(top.to_owned())))
        .child(
            div()
                .text_xs()
                .text_color(theme.muted)
                .child(line(under.to_owned())),
        )
        .into_any_element()
}

fn mark_tile(theme: &Theme, mark: &Mark) -> Div {
    let tile = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(MARK))
        .rounded_lg()
        .bg(theme.bubble);
    match mark {
        Mark::Picture(path) => tile.child(img(path.clone()).size(px(MARK * 0.56))),
        Mark::Letter(letter) => tile.child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted)
                .child(letter.clone()),
        ),
    }
}

/// The button at a row's end that removes the thing, named by `tooltip`.
pub(crate) fn remove(theme: &Theme, id: SharedString, tooltip: &'static str) -> Stateful<Div> {
    let selector = id.to_string();
    div()
        .id(id)
        .debug_selector(move || selector.clone())
        .flex()
        .items_center()
        .justify_center()
        .size(px(BUTTON))
        .rounded_md()
        .cursor_pointer()
        .hover(|button| button.bg(theme.danger_soft))
        .child(
            svg()
                .path(TRASH_ICON)
                .size(px(BUTTON_ICON))
                .text_color(theme.muted),
        )
        .tooltip(tip(vec![SharedString::new_static(tooltip)]))
}

#[cfg(test)]
#[path = "table.test.rs"]
mod tests;
