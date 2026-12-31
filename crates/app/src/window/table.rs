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
use gpui::relative;
use gpui::svg;
use unicode_segmentation::UnicodeSegmentation;

use crate::window::focus::TabStopExt;
use crate::window::fold::Folded;
use crate::window::icons::CHEVRON_ICON;
use crate::window::icons::CHEVRON_RIGHT_ICON;
use crate::window::icons::CHEVRON_UP_ICON;
use crate::window::icons::PLUS_ICON;
use crate::window::icons::TRASH_ICON;
use crate::window::line::line;
use crate::window::parts::tip;
use crate::window::removal;
use crate::window::removal::Asks;
use crate::window::removal::Remover;
use crate::window::skeleton::Awaited;
use crate::window::skeleton::Skeleton;
use crate::window::skeleton::breathing;
use crate::window::theme::Theme;
use crate::window::tokens::MARK_SIDE;
use crate::window::tokens::ROW_BUTTON;
use crate::words::removals::Removal;
use gpui::px;

const BUTTON_ICON: f32 = 16.;
const UNDER_SKELETON: f32 = 64.;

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
/// name. While the picture is still being looked up, the tile waits empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    Picture(PathBuf),
    Icon(&'static str),
    Letter(String),
    Reading,
    /// The plus of the row that adds a thing, quieter than the things' own marks.
    Add,
}

impl Mark {
    /// The thing's picture when there is one, or else the first letter of `name`.
    pub(crate) fn picture_or_letter(picture: Option<PathBuf>, name: &str) -> Self {
        match picture {
            Some(path) => Self::Picture(path),
            None => Self::Letter(name.graphemes(true).next().unwrap_or("?").to_uppercase()),
        }
    }

    /// Like `picture_or_letter`, for a picture still being looked up: the letter shows only
    /// once the look found none.
    pub(crate) fn looked_up(picture: Awaited<Option<PathBuf>>, name: &str) -> Self {
        match picture {
            Awaited::Reading => Self::Reading,
            Awaited::Known(picture) => Self::picture_or_letter(picture, name),
        }
    }
}

type Opens = dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static;

/// A row: one cell for each column, the button that removes the thing, which shows when the
/// pointer rests on the row, what a click on the row does, and what shows under its cells. Its
/// key names it among the table's rows and scopes what its cells keep from frame to frame,
/// such as a skeleton's breath, so two rows never share it.
pub(crate) struct Row {
    key: SharedString,
    cells: Vec<AnyElement>,
    remove: Option<Remover>,
    open: Option<Box<Opens>>,
    leaves: bool,
    below: Option<AnyElement>,
    fold: Option<AnyElement>,
    folded_out: bool,
    sought: Option<AnyElement>,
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
            fold: None,
            folded_out: false,
            sought: None,
        }
    }

    pub(crate) fn removed_by(mut self, button: Remover) -> Self {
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

    /// Shows `below` across the row's whole width, under its cells.
    pub(crate) fn below(mut self, below: Option<AnyElement>) -> Self {
        self.below = below;
        self
    }

    /// Fills the row with the selection color, for the row the owner asked for from outside the
    /// table, with `over` drawn across it, such as what brings it into view.
    pub(crate) fn sought(mut self, over: impl IntoElement) -> Self {
        self.sought = Some(over.into_any_element());
        self
    }

    /// Folds `part` out under the row, and under what `below` holds, and back in, drawing
    /// `content` for what it holds. The row's mark points up while the part opens.
    pub(crate) fn folds<T>(
        mut self,
        part: Option<Folded<'_, T>>,
        content: impl FnOnce(&T) -> Div,
    ) -> Self {
        self.folded_out = part.as_ref().is_some_and(Folded::opens);
        self.fold = part.map(|part| part.body(content(part.item).pb_4()));
        self
    }
}

/// The table of `rows` under `columns`. Every row keeps room at its end for a remove button
/// when any row has one, and for the fold mark when any row opens, so the columns line up.
pub(crate) fn table(theme: &Theme, columns: &[Column], rows: Vec<Row>) -> Div {
    let removable = rows.iter().any(|row| row.remove.is_some());
    let opening = rows.iter().any(|row| row.open.is_some());
    let header = line_up(
        None,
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
                .into_button()
                .opacity(0.)
                .group_hover(group.clone(), |button| button.opacity(1.))
                .into_any_element()
        });
        let folded_out = row.folded_out;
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
            Some(&row.key),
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
            None => cells.id(row.key).into_any_element(),
        };
        let sought = row.sought.is_some();
        div()
            .group(group)
            .relative()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(theme.line)
            .when(sought, |row| row.bg(theme.selection))
            .children(row.sought)
            .child(cells)
            .children(row.below.map(|below| div().px_4().pb_4().child(below)))
            .children(row.fold.map(|fold| div().px_4().child(fold)))
            .into_any_element()
    });
    crate::window::form::card(theme)
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(header)
        .children(rows)
}

fn line_up(
    key: Option<&SharedString>,
    columns: &[Column],
    cells: impl Iterator<Item = AnyElement>,
    remove: Option<AnyElement>,
    fold: Option<AnyElement>,
) -> Div {
    let lead = key.map(|key| format!("{key}-lead"));
    div()
        .flex()
        .items_center()
        .gap_4()
        .px_4()
        .children(
            columns
                .iter()
                .zip(cells)
                .enumerate()
                .map(|(at, (column, cell))| {
                    let slot = div().flex().items_center().min_w_0();
                    let slot = match (at, &lead) {
                        (0, Some(lead)) => {
                            let lead = lead.clone();
                            slot.debug_selector(move || lead.clone())
                        }
                        _ => slot,
                    };
                    match column.width {
                        Width::Share(share) => slot.flex_none().w(relative(share)),
                        Width::Rest => slot.flex_1(),
                        Width::Fixed(points) => slot.flex_none().w(px(points)),
                    }
                    .child(cell)
                }),
        )
        .children(
            [remove, fold]
                .into_iter()
                .flatten()
                .map(|end| div().flex_none().w(px(ROW_BUTTON)).child(end)),
        )
}

/// The row under a table, or alone on its card, that adds a thing: the plus in the tile where
/// the rows put their marks and `label` where they put their names, lined up with them. It is
/// keyed `key`, and a click on it, or Enter, calls `open`.
pub(crate) fn add_row(
    theme: &Theme,
    key: &'static str,
    label: &'static str,
    open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let key = SharedString::new_static(key);
    let cell = div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap_3()
        .child(mark_tile(theme, &Mark::Add))
        .child(
            div()
                .text_size(px(14.))
                .text_color(theme.muted)
                .child(line(label)),
        )
        .into_any_element();
    let rest = [Column {
        name: "",
        width: Width::Rest,
    }];
    line_up(Some(&key), &rest, std::iter::once(cell), None, None)
        .py_2p5()
        .id(key.clone())
        .debug_selector(move || key.to_string())
        .cursor_pointer()
        .hover(|row| row.bg(theme.bubble))
        .in_tab_order(theme)
        .on_click(open)
}

/// The cell that opens a row: the mark, the name on one line, and under it one `muted` line,
/// such as the address the thing lives at, unless `under` is empty. While `under` is still
/// being read, a skeleton takes its line. Both lines take the cell's whole width.
pub(crate) fn named<'a>(
    theme: &Theme,
    mark: &Mark,
    name: &str,
    under: impl Into<Awaited<&'a str>>,
) -> AnyElement {
    let under = match under.into() {
        Awaited::Known("") => None,
        Awaited::Known(under) => Some(line(under.to_owned()).into_any_element()),
        Awaited::Reading => {
            Some(Skeleton::words(theme, "under-skeleton", UNDER_SKELETON).into_any_element())
        }
    };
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
                .when_some(under, |lines, under| {
                    lines.child(div().text_xs().text_color(theme.muted).child(under))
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
        .size(px(MARK_SIDE))
        .rounded_lg()
        .bg(theme.bubble);
    match mark {
        Mark::Picture(path) => tile.child(img(path.clone()).size(px(MARK_SIDE * 0.56))),
        Mark::Icon(icon) => tile.child(
            svg()
                .path(*icon)
                .size(px(MARK_SIDE / 2.))
                .text_color(theme.text),
        ),
        Mark::Add => tile.child(
            svg()
                .path(PLUS_ICON)
                .size(px(MARK_SIDE * 0.44))
                .text_color(theme.muted),
        ),
        Mark::Letter(letter) => tile.child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted)
                .child(letter.clone()),
        ),
        Mark::Reading => div()
            .flex_none()
            .debug_selector(|| String::from("mark-skeleton"))
            .child(breathing("mark-skeleton", tile)),
    }
}

/// The button at a row's end that asks whether to remove the thing called `name`, and runs
/// `remove` on a yes.
pub(crate) fn remove<V: Asks>(
    theme: &Theme,
    id: SharedString,
    said: &'static Removal,
    name: impl Into<SharedString>,
    cx: &mut Context<V>,
    remove: impl Fn(&mut V, &mut Context<V>) + 'static,
) -> Remover {
    let selector = id.to_string();
    removal::asks(
        div()
            .id(id)
            .debug_selector(move || selector.clone())
            .flex()
            .items_center()
            .justify_center()
            .size(px(ROW_BUTTON))
            .rounded_md()
            .cursor_pointer()
            .hover(|button| button.bg(theme.danger_soft))
            .child(
                svg()
                    .path(TRASH_ICON)
                    .size(px(BUTTON_ICON))
                    .text_color(theme.muted),
            )
            .tooltip(tip(vec![SharedString::new_static(said.button)])),
        theme,
        said,
        name,
        cx,
        remove,
    )
}

#[cfg(test)]
#[path = "table.test.rs"]
mod tests;
