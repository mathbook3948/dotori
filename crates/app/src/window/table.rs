//! A list of things that share the same facts, such as the linked sites in the vault, drawn as a
//! table on one card: a header row of column names, then a row for each thing, each opening with
//! its mark and name. Every list of that kind in the windows is drawn this way.

use std::path::PathBuf;

use gpui::AnyElement;
use gpui::App;
use gpui::ClickEvent;
use gpui::Div;
use gpui::FontWeight;
use gpui::Hsla;
use gpui::SharedString;
use gpui::Stateful;
use gpui::Window;
use gpui::div;
use gpui::img;
use gpui::prelude::*;
use gpui::px;
use gpui::relative;
use gpui::svg;
use unicode_segmentation::UnicodeSegmentation;

use crate::window::focus::TabStopExt;
use crate::window::line::line;
use crate::window::parts::CHEVRON_ICON;
use crate::window::parts::CHEVRON_RIGHT_ICON;
use crate::window::parts::CHEVRON_UP_ICON;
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
    /// This many points, for what has one size, such as a switch.
    Fixed(f32),
}

/// A column: its name in the header row and its width.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Column {
    pub(crate) name: &'static str,
    pub(crate) width: Width,
}

/// What opens a row: the thing's own picture, an icon for its kind, or the first letter of its
/// name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    Picture(PathBuf),
    Icon(&'static str),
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

type Opens = dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static;

/// A row: one cell for each column, the button that removes the thing, which shows when the
/// pointer rests on the row, and what a click on the row does, such as fold out what `below`
/// holds under it.
pub(crate) struct Row {
    key: SharedString,
    cells: Vec<AnyElement>,
    remove: Option<Stateful<Div>>,
    open: Option<Box<Opens>>,
    leaves: bool,
    below: Option<AnyElement>,
    folded_out: Option<bool>,
    room_below: bool,
}

impl Row {
    pub(crate) fn new(key: impl Into<SharedString>, cells: Vec<AnyElement>) -> Self {
        Self {
            key: key.into(),
            cells,
            remove: None,
            open: None,
            leaves: false,
            below: None,
            folded_out: None,
            room_below: true,
        }
    }

    pub(crate) fn removed_by(mut self, button: Stateful<Div>) -> Self {
        self.remove = Some(button);
        self
    }

    /// A click anywhere on the row, or Enter on it, calls `open`.
    pub(crate) fn opens(
        mut self,
        open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.open = Some(Box::new(open));
        self
    }

    /// Like `opens`, for a row whose click leaves the table for another screen, so it marks
    /// the row with a chevron to the right instead of one that folds down.
    pub(crate) fn leads(
        mut self,
        open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.leaves = true;
        self.opens(open)
    }

    /// Marks the row as folded out, or not, whatever `below` holds: for a row that shows lines
    /// under its cells, such as its state, while it is shut.
    pub(crate) fn folded_out(mut self, out: bool) -> Self {
        self.folded_out = Some(out);
        self
    }

    /// Shows `below` across the row's whole width, under its cells.
    pub(crate) fn below(mut self, below: Option<AnyElement>) -> Self {
        self.below = below;
        self
    }

    /// Like `below`, for what folds out of the row and back in: it keeps the room under it
    /// itself, so that room folds with it, and the row's mark points up while it is `open`.
    pub(crate) fn folds(mut self, open: bool, below: Option<AnyElement>) -> Self {
        self.below = below;
        self.room_below = false;
        self.folded_out = Some(open);
        self
    }
}

/// The table of `rows` under `columns`. Every row keeps room at its end for a remove button
/// when any row has one, and for the fold mark when any row opens, so the columns line up.
pub(crate) fn table(theme: &Theme, columns: &[Column], rows: Vec<Row>) -> Div {
    let removable = rows.iter().any(|row| row.remove.is_some());
    let opening = rows.iter().any(|row| row.open.is_some());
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
        opening.then(|| div().into_any_element()),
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
        let folded_out = row.folded_out.unwrap_or(row.below.is_some());
        let fold = row.open.is_some().then(|| {
            svg()
                .path(if row.leaves {
                    CHEVRON_RIGHT_ICON
                } else if folded_out {
                    CHEVRON_UP_ICON
                } else {
                    CHEVRON_ICON
                })
                .size(px(BUTTON_ICON))
                .text_color(if folded_out { theme.text } else { theme.muted })
                .into_any_element()
        });
        let cells = line_up(
            columns,
            row.cells.into_iter(),
            removable.then(|| remove.unwrap_or_else(|| div().into_any_element())),
            opening.then(|| {
                div()
                    .flex()
                    .justify_center()
                    .children(fold)
                    .into_any_element()
            }),
        )
        .py_2p5();
        let cells = match row.open {
            Some(open) => {
                let selector = row.key.to_string();
                cells
                    .id(SharedString::from(selector.clone()))
                    .debug_selector(move || selector.clone())
                    .cursor_pointer()
                    .hover(|row| row.bg(theme.bubble))
                    .in_tab_order(theme)
                    .on_click(open)
                    .into_any_element()
            }
            None => cells.into_any_element(),
        };
        div()
            .group(group)
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(theme.line)
            .child(cells)
            .children(row.below.map(|below| {
                div()
                    .px_4()
                    .when(row.room_below, |room| room.pb_4())
                    .child(below)
            }))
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
    remove: Option<AnyElement>,
    fold: Option<AnyElement>,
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
                Width::Fixed(points) => slot.flex_none().w(px(points)),
            }
            .child(cell)
        }))
        .children(
            [remove, fold]
                .into_iter()
                .flatten()
                .map(|end| div().flex_none().w(px(BUTTON)).child(end)),
        )
}

/// The cell that opens a row: the mark, the name on one line, and under it one `muted` line,
/// such as the address the thing lives at, unless `under` is empty. Both lines take the cell's
/// whole width.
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
                .when(!under.is_empty(), |lines| {
                    lines.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted)
                            .child(line(under.to_owned())),
                    )
                }),
        )
        .into_any_element()
}

/// A cell of words on one line in `color`, such as a state said in `ok` or `warn`.
pub(crate) fn said(text: impl Into<SharedString>, color: impl Into<Hsla>) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .text_size(px(13.))
        .text_color(color)
        .child(line(text))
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

/// The square tile that holds a row's mark.
pub(crate) fn mark_tile(theme: &Theme, mark: &Mark) -> Div {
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
        Mark::Icon(icon) => {
            tile.child(svg().path(*icon).size(px(MARK / 2.)).text_color(theme.text))
        }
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
