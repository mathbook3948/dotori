//! dotori's replies drawn with the light markdown models write: lists, headings, bold, italic,
//! strikethrough, inline code, fenced code, tables and links. Anything else stays as written, and
//! copying a reply still copies its text.

use std::hash::DefaultHasher;
use std::hash::Hash;
use std::hash::Hasher;

use gpui::AnyElement;
use gpui::App;
use gpui::Bounds;
use gpui::ClickEvent;
use gpui::Div;
use gpui::Element;
use gpui::ElementId;
use gpui::FontStyle;
use gpui::FontWeight;
use gpui::GlobalElementId;
use gpui::InspectorElementId;
use gpui::LayoutId;
use gpui::Pixels;
use gpui::RenderOnce;
use gpui::SharedString;
use gpui::TextRun;
use gpui::TextStyleRefinement;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::relative;

use dotori_core::markdown::Align;
use dotori_core::markdown::Block;
use dotori_core::markdown::Cell;
use dotori_core::markdown::Run;
use dotori_core::markdown::Word;
use dotori_core::markdown::addresses;
use dotori_core::markdown::blocks;
use dotori_http::WebAddress;

use crate::window::focus::TabStopExt;
use crate::window::hug::placed;
use crate::window::parts::Copied;
use crate::window::parts::MONO;
use crate::window::parts::SMALL_BUTTON_ICON;
use crate::window::parts::SMALL_BUTTON_SIDE;
use crate::window::parts::copy_button;
use crate::window::parts::open_web;
use crate::window::parts::prose_by;
use crate::window::parts::prose_in;
use crate::window::select::Joint;
use crate::window::select::Pen;
use crate::window::spaced;
use crate::window::theme::Theme;
use crate::window::wheel::Sideways;
use crate::window::wheel::Wheel;
use crate::window::wheel::sideways;

/// A reply drawn block by block, its words drawn by `pen` so the owner can select them.
///
/// A table's columns are as wide as their longest cells while the reply has room. With less
/// room the row shares its width out evenly, and a column takes no more than its longest cell
/// and no less than its longest word, so short columns stay on one line and what they leave goes
/// to the columns of longer text. Widths are measured when the table is laid out, in the text
/// style around it. A table wider than the reply scrolls sideways out to the bubble's edges, so
/// the columns it hides are cut off at an edge, and a bar under its last row shows how much of
/// it is in sight and moves it. Copied, its cells are parted by tabs and its rows by lines.
///
/// A fenced code block keeps a strip along its right for its copy button, so the code never
/// runs under it. The button shows while the pointer is on the block or the keys reached it,
/// copies that block's code alone, and keeps its check while the block stays drawn.
pub(crate) fn rich(text: &str, theme: &Theme, pen: &Pen) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .children(blocks(text).into_iter().enumerate().map(|(n, block)| {
            match block {
                Block::Gap => div().h(px(6.)),
                Block::Line(words) => line(&words, Joint::Newline, theme, pen),
                Block::Heading(words) => line(&words, Joint::Newline, theme, pen)
                    .pt(px(2.))
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD),
                Block::Item { depth, mark, words } => div()
                    .flex()
                    .gap_2()
                    .pl(px(depth as f32 * INDENT))
                    .child(
                        div()
                            .flex_none()
                            .min_w(px(12.))
                            .text_color(theme.primary)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(mark),
                    )
                    .child(div().flex_1().min_w_0().child(line(
                        &words,
                        Joint::Newline,
                        theme,
                        pen,
                    ))),
                Block::Code(lines) => code(n, lines.join("\n"), theme, pen),
                Block::Table {
                    columns,
                    head,
                    rows,
                } => table(n, &columns, &head, &rows, theme, pen),
            }
        }))
}

/// A message a person typed, on the owner's fill: every mark as typed, and the addresses in it
/// as links in the message's own color.
pub(crate) fn typed(text: &str, theme: &Theme, pen: &Pen) -> Div {
    prose_by(text, |word, joint, spaced| {
        let runs = addresses(&word);
        if runs.iter().all(|run| run.link.is_none()) {
            return pen.word(word, joint, spaced);
        }
        joined(&runs, joint, |run, joint, last| {
            let place = pen.place();
            let word = pen.word(run.text.clone(), joint, spaced && last);
            match page_of(run) {
                Some(page) => leading(word, page, place, Reach::default(), theme, pen),
                None => word,
            }
        })
    })
}

/// Whether [`rich`] draws `text` as one line while there is room for it: one paragraph, heading
/// or item, with no table or fenced code.
pub(crate) fn is_one_line(text: &str) -> bool {
    matches!(
        blocks(text).as_slice(),
        [Block::Line(_) | Block::Heading(_) | Block::Item { .. }]
    )
}

fn code(n: usize, text: String, theme: &Theme, pen: &Pen) -> Div {
    let group = SharedString::from(format!("code-{n}"));
    div()
        .group(group.clone())
        .relative()
        .my(px(2.))
        .pl(px(CODE_INSET))
        .pr(px(CODE_COPY_INSET + SMALL_BUTTON_SIDE + CODE_COPY_INSET))
        .py(px(CODE_TOP))
        .rounded_lg()
        .bg(theme.bubble)
        .child(
            div()
                .font_family(MONO)
                .text_size(px(CODE_SIZE))
                .line_height(px(CODE_LINE))
                .child(prose_in(&text, Some(pen))),
        )
        .child(
            div()
                .absolute()
                .top(px(CODE_TOP + (CODE_LINE - SMALL_BUTTON_SIDE) / 2.))
                .right(px(CODE_COPY_INSET))
                .child(CodeCopy {
                    n,
                    text,
                    group,
                    theme: *theme,
                }),
        )
}

#[derive(IntoElement)]
struct CodeCopy {
    n: usize,
    text: String,
    group: SharedString,
    theme: Theme,
}

impl RenderOnce for CodeCopy {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = SharedString::from(format!("code-copy-{}", self.n));
        let marks = window.use_keyed_state(("code-marks", self.n), cx, |_, _| Copied::default());
        let (copied, turned) = marks.read(cx).of(&id);
        let theme = self.theme;
        let text = self.text;
        copy_button(
            &theme,
            id.clone(),
            copied,
            turned,
            SMALL_BUTTON_SIDE,
            SMALL_BUTTON_ICON,
            theme.surface,
        )
        .in_tab_order(&theme)
        .when(!copied, |copy| {
            copy.opacity(0.)
                .group_hover(self.group, |copy| copy.opacity(1.))
                .in_focus(|copy| copy.opacity(1.))
        })
        .on_click(move |_, _, cx| {
            marks.update(cx, |marks, cx| {
                Copied::copy(marks, |marks| marks, id.clone(), text.clone(), cx);
            });
        })
    }
}

fn table(
    n: usize,
    columns: &[Align],
    head: &[Cell],
    rows: &[Vec<Cell>],
    theme: &Theme,
    pen: &Pen,
) -> Div {
    let head: Vec<Cell> = head.iter().map(bolded).collect();
    let all: Vec<&[Cell]> = std::iter::once(head.as_slice())
        .chain(rows.iter().map(Vec::as_slice))
        .collect();
    let last = all.len() - 1;
    let drawn = all
        .iter()
        .enumerate()
        .map(|(at, cells)| {
            let shell = div()
                .flex()
                .when(at > 0, |row| {
                    row.pt(px(ROW_PAD)).border_t_1().border_color(theme.line)
                })
                .when(at < last, |row| row.pb(px(ROW_PAD)));
            let cells = cells
                .iter()
                .zip(columns)
                .enumerate()
                .map(|(column, (cell, align))| {
                    let joint = if column == 0 {
                        Joint::Newline
                    } else {
                        Joint::Cell
                    };
                    let words = if cell.is_empty() {
                        div().child(pen.word(SharedString::default(), joint, false))
                    } else {
                        line(cell, joint, theme, pen)
                    };
                    div().child(match align {
                        Align::Start => words,
                        Align::Center => words.justify_center(),
                        Align::End => words.justify_end(),
                    })
                })
                .collect();
            (shell, cells)
        })
        .collect();
    div().child(Table {
        id: n,
        count: columns.len(),
        words: all.iter().map(|cells| cells.to_vec()).collect(),
        rows: drawn,
        shown: None,
    })
}

struct Table {
    id: usize,
    count: usize,
    words: Vec<Vec<Cell>>,
    rows: Vec<(Div, Vec<Div>)>,
    shown: Option<AnyElement>,
}

impl IntoElement for Table {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Table {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(("table", self.id).into())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let count = self.count;
        let style = window.text_style();
        let mut hasher = DefaultHasher::new();
        let size = f32::from(style.font_size.to_pixels(window.rem_size()));
        let scale = window.scale_factor();
        (&self.words, style.font(), size.to_bits(), scale.to_bits()).hash(&mut hasher);
        let content = hasher.finish();
        let id = id.expect("a table has an id");
        let kept = window.with_element_state(id, |kept: Option<Kept>, window| {
            let (columns, wheel) = match kept {
                Some(Kept { columns, wheel }) => (Some(columns), wheel),
                None => (None, Wheel::sideways()),
            };
            let columns = columns
                .filter(|columns| columns.content == content)
                .unwrap_or_else(|| Columns::measure(content, &self.words, count, window));
            let kept = Kept { columns, wheel };
            (kept.clone(), kept)
        });
        let Kept { columns, wheel } = kept;
        let Columns { wide, least, .. } = columns;
        let pad = |column: usize| {
            let gap = f32::from(px(CELL_GAP / 2.));
            let before = if column == 0 { 0. } else { gap };
            let after = if column + 1 == count { 0. } else { gap };
            (before, after)
        };
        let whole = |column: usize, width: f32| {
            let (before, after) = pad(column);
            ((width * scale).ceil() + ROUNDING) / scale + before + after
        };
        let wide: Vec<f32> = wide.iter().enumerate().map(|(c, w)| whole(c, *w)).collect();
        let least: Vec<f32> = least
            .iter()
            .enumerate()
            .map(|(c, w)| whole(c, *w))
            .collect();
        let after = |widths: &[f32]| {
            let mut sums = vec![0_f32; widths.len() + 1];
            for column in (0..widths.len()).rev() {
                sums[column] = sums[column + 1] + widths[column];
            }
            sums
        };
        let least_after = after(&least);
        let wide_after = after(&wide);
        let rows = std::mem::take(&mut self.rows)
            .into_iter()
            .map(|(shell, cells)| {
                let written = cells.len();
                let shell = shell.children(cells.into_iter().enumerate().map(|(column, cell)| {
                    let (before, after) = pad(column);
                    cell.flex_basis(px(0.))
                        .flex_grow()
                        .min_w(px(least[column]))
                        .max_w(px(wide[column]))
                        .pl(px(before))
                        .pr(px(after))
                }));
                let missing = count - written;
                shell.when(missing > 0, |shell| {
                    let mut rest = div()
                        .flex_basis(px(0.))
                        .min_w(px(least_after[written]))
                        .max_w(px(wide_after[written]));
                    rest.style().flex_grow = Some(missing as f32);
                    shell.child(rest)
                })
            });
        let needs = px(least_after[0]) + px(2. * REPLY_PAD);
        let rows = div().px(px(REPLY_PAD)).min_w(needs).children(rows);
        let mut shown = placed(
            div()
                .my(px(4.))
                .w(px(wide_after[0]))
                .max_w(relative(1.))
                .child(
                    div()
                        .mx(px(-REPLY_PAD))
                        .child(sideways(("table", self.id), &wheel).child(rows))
                        .child(wheel.bar_below(needs)),
                ),
        )
        .into_any_element();
        let layout = shown.request_layout(window, cx);
        self.shown = Some(shown);
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        if let Some(shown) = self.shown.as_mut() {
            shown.prepaint(window, cx);
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(shown) = self.shown.as_mut() {
            shown.paint(window, cx);
        }
    }
}

#[derive(Clone)]
struct Kept {
    columns: Columns,
    wheel: Wheel<Sideways>,
}

#[derive(Clone)]
struct Columns {
    content: u64,
    wide: Vec<f32>,
    least: Vec<f32>,
}

impl Columns {
    fn measure(content: u64, rows: &[Vec<Cell>], count: usize, window: &Window) -> Self {
        let mut wide = vec![0_f32; count];
        let mut least = vec![0_f32; count];
        let space = f32::from(spaced::width(window, &TextStyleRefinement::default()));
        for row in rows {
            for (column, cell) in row.iter().enumerate() {
                let sizes: Vec<f32> = cell.iter().map(|word| word_width(word, window)).collect();
                let spaces = space * sizes.len().saturating_sub(1) as f32;
                wide[column] = wide[column].max(sizes.iter().sum::<f32>() + spaces);
                least[column] = least[column].max(sizes.iter().copied().fold(0., f32::max));
            }
        }
        Self {
            content,
            wide,
            least,
        }
    }
}

fn bolded(cell: &Cell) -> Cell {
    cell.iter()
        .map(|word| {
            word.iter()
                .map(|run| Run {
                    bold: true,
                    ..run.clone()
                })
                .collect()
        })
        .collect()
}

fn word_width(word: &Word, window: &Window) -> f32 {
    let style = window.text_style();
    let size = style.font_size.to_pixels(window.rem_size());
    word.iter()
        .map(|run| {
            let mut font = style.font();
            let mut font_size = size;
            let mut pad = 0.;
            if run.bold {
                font.weight = FontWeight::BOLD;
            }
            if run.italic {
                font.style = FontStyle::Italic;
            }
            if run.code {
                font.family = MONO.into();
                font_size = px(CODE_SIZE);
                pad = f32::from(px(2. * CODE_PAD));
            }
            let shaped = window.text_system().shape_line(
                SharedString::from(run.text.clone()),
                font_size,
                &[TextRun {
                    len: run.text.len(),
                    font,
                    color: style.color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }],
                None,
            );
            f32::from(shaped.width) + pad
        })
        .sum()
}

fn line(words: &[Word], first: Joint, theme: &Theme, pen: &Pen) -> Div {
    let last = words.len().saturating_sub(1);
    let link_at = |n: usize, end: fn(&Word) -> Option<&Run>| {
        end(words.get(n)?).and_then(|run| run.link.as_deref())
    };
    div().child(
        spaced::words().children(words.iter().enumerate().map(|(n, word)| {
            let first = if n == 0 { first } else { Joint::Space };
            let spaced = n < last;
            let before = n
                .checked_sub(1)
                .and_then(|n| link_at(n, |word| word.last()));
            let after = link_at(n + 1, |word| word.first());
            placed(match word.as_slice() {
                [] => div().w(px(0.)),
                runs => joined(runs, first, |run, joint, last| {
                    let link = run.link.as_deref();
                    let reach = Reach {
                        goes_on: joint == Joint::Space && link.is_some() && link == before,
                        into_next: last && link.is_some() && link == after,
                    };
                    drawn(run, reach, theme, pen, joint, spaced && last)
                }),
            })
        })),
    )
}

fn joined(runs: &[Run], first: Joint, draw: impl Fn(&Run, Joint, bool) -> Div) -> Div {
    if let [run] = runs {
        return draw(run, first, true);
    }
    let linked = runs.iter().any(|run| run.link.is_some());
    div()
        .flex()
        .map(|word| {
            if linked {
                word.items_end()
            } else {
                word.items_start()
            }
        })
        .min_w_0()
        .children(runs.iter().enumerate().map(|(k, run)| {
            let joint = if k == 0 { first } else { Joint::Joined };
            let shown = draw(run, joint, k + 1 == runs.len());
            if run.link.is_some() {
                shown
            } else {
                shown.flex_none()
            }
        }))
}

fn drawn(run: &Run, reach: Reach, theme: &Theme, pen: &Pen, joint: Joint, spaced: bool) -> Div {
    let place = pen.place();
    let word = if run.code {
        pen.word(run.text.clone(), joint, false)
            .px(px(CODE_PAD))
            .rounded_sm()
            .bg(theme.bubble)
            .font_family(MONO)
            .text_size(px(CODE_SIZE))
    } else {
        pen.word(run.text.clone(), joint, spaced)
            .when(run.bold, |word| word.font_weight(FontWeight::BOLD))
            .when(run.italic, |word| word.italic())
            .when(run.strike, |word| word.line_through())
    };
    match page_of(run) {
        Some(page) => leading(word.text_color(theme.link), page, place, reach, theme, pen),
        None => word,
    }
}

fn page_of(run: &Run) -> Option<WebAddress> {
    WebAddress::parse(run.link.as_deref()?).ok()
}

#[derive(Clone, Copy, Default)]
struct Reach {
    goes_on: bool,
    into_next: bool,
}

fn leading(
    word: Div,
    page: WebAddress,
    (line, piece): (usize, usize),
    reach: Reach,
    theme: &Theme,
    pen: &Pen,
) -> Div {
    let selection = pen.selection().clone();
    let id = SharedString::from(format!("link-{line}-{piece}"));
    let selector = id.clone();
    div().min_w_0().child(
        word.id(id)
            .debug_selector(move || selector.to_string())
            .underline()
            .cursor_pointer()
            .when(reach.into_next, |word| {
                word.relative().child(
                    div()
                        .absolute()
                        .top_0()
                        .left(relative(1.))
                        .child(SharedString::new_static("\u{a0}")),
                )
            })
            .in_tab_order(theme)
            .tab_stop(!reach.goes_on)
            .on_click(move |event, _, cx| {
                if matches!(event, ClickEvent::Mouse(_)) && selection.holds_words() {
                    return;
                }
                open_web(&page, cx);
            }),
    )
}

/// How far a reply's words sit in from the sides of its bubble.
pub(crate) const REPLY_PAD: f32 = 16.;
const INDENT: f32 = 16.;
const CODE_SIZE: f32 = 12.5;
const CODE_PAD: f32 = 3.;
const CODE_INSET: f32 = 12.;
const CODE_TOP: f32 = 8.;
const CODE_LINE: f32 = 19.;
const CODE_COPY_INSET: f32 = 8.;
const CELL_GAP: f32 = 24.;
const ROW_PAD: f32 = 8.;
const ROUNDING: f32 = 1.;

#[cfg(test)]
#[path = "rich.test.rs"]
mod tests;
