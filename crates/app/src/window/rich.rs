//! dotori's replies drawn with the light markdown models write: lists, headings, bold, inline code,
//! fenced code and tables. Anything else stays as written, and copying a reply still copies its
//! text.

use std::hash::DefaultHasher;
use std::hash::Hash;
use std::hash::Hasher;

use gpui::AnyElement;
use gpui::App;
use gpui::Bounds;
use gpui::Div;
use gpui::Element;
use gpui::ElementId;
use gpui::FontWeight;
use gpui::GlobalElementId;
use gpui::InspectorElementId;
use gpui::LayoutId;
use gpui::Pixels;
use gpui::SharedString;
use gpui::TextRun;
use gpui::TextStyleRefinement;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::relative;

use crate::window::hug::placed;
use crate::window::parts::MONO;
use crate::window::parts::prose_in;
use crate::window::select::Joint;
use crate::window::select::Pen;
use crate::window::spaced;
use crate::window::theme::Theme;
use crate::window::zoom::pt;

/// A stretch of a word drawn one way.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Run {
    pub(crate) text: String,
    pub(crate) bold: bool,
    pub(crate) code: bool,
}

/// What a space separates. Empty when spaces follow each other, so their width is kept.
pub(crate) type Word = Vec<Run>;

/// One block of a reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Block {
    Gap,
    Line(Vec<Word>),
    Heading(Vec<Word>),
    Item {
        depth: usize,
        mark: String,
        words: Vec<Word>,
    },
    Code(Vec<String>),
    /// A table: a header row, a row under it that sets each column's alignment, such as `:---:`,
    /// with as many cells, and the rows after them up to a line without a pipe. Pipes part the
    /// cells and a pipe after a backslash stays in its cell. A row keeps the cells written in it,
    /// so it may have fewer than the header, and one with more loses the extra.
    Table {
        columns: Vec<Align>,
        head: Vec<Cell>,
        rows: Vec<Vec<Cell>>,
    },
}

/// The words of one cell of a table.
pub(crate) type Cell = Vec<Word>;

/// Which side of its column a cell's words keep to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Align {
    Start,
    Center,
    End,
}

/// Splits a reply into the blocks it is drawn as.
pub(crate) fn blocks(text: &str) -> Vec<Block> {
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| line.trim_end_matches('\r').replace('\t', "    "))
        .collect();
    let mut blocks = Vec::new();
    let mut fenced: Option<(&str, Vec<String>)> = None;
    let mut at = 0;
    while let Some(line) = lines.get(at) {
        at += 1;
        if fence(line) {
            match fenced.take() {
                Some((_, code)) => blocks.push(Block::Code(code)),
                None => fenced = Some((line, Vec::new())),
            }
            continue;
        }
        if let Some((_, code)) = fenced.as_mut() {
            code.push(line.clone());
            continue;
        }
        if line.trim().is_empty() {
            if !matches!(blocks.last(), None | Some(Block::Gap)) {
                blocks.push(Block::Gap);
            }
            continue;
        }
        if let Some((block, taken)) = table_at(&lines[at - 1..]) {
            blocks.push(block);
            at += taken - 1;
            continue;
        }
        blocks.push(block(line));
    }
    if let Some((_, code)) = fenced.as_mut() {
        while code.last().is_some_and(|line| line.trim().is_empty()) {
            code.pop();
        }
    }
    match fenced {
        Some((opened, code)) if code.is_empty() => blocks.push(Block::Line(words(opened))),
        Some((_, code)) => blocks.push(Block::Code(code)),
        None => {}
    }
    while matches!(blocks.last(), Some(Block::Gap)) {
        blocks.pop();
    }
    blocks
}

fn table_at(lines: &[String]) -> Option<(Block, usize)> {
    let [head, rule, rest @ ..] = lines else {
        return None;
    };
    let head = cells(head)?;
    let columns = cells(rule)?
        .iter()
        .map(|cell| align(cell))
        .collect::<Option<Vec<_>>>()?;
    if columns.len() != head.len() {
        return None;
    }
    let rows: Vec<Vec<String>> = rest.iter().map_while(|line| cells(line)).collect();
    let taken = 2 + rows.len();
    let row = |cells: Vec<String>| -> Vec<Cell> {
        cells
            .iter()
            .take(columns.len())
            .map(|cell| {
                if cell.is_empty() {
                    Vec::new()
                } else {
                    words(cell)
                }
            })
            .collect()
    };
    let block = Block::Table {
        head: row(head),
        rows: rows.into_iter().map(row).collect(),
        columns,
    };
    Some((block, taken))
}

fn cells(line: &str) -> Option<Vec<String>> {
    let line = line.trim();
    if fence(line) {
        return None;
    }
    let mut cells = vec![String::new()];
    let mut pipes = 0;
    let mut chars = line.chars().peekable();
    while let Some(char) = chars.next() {
        let cell = cells.last_mut().expect("a cell is always open");
        match char {
            '\\' if chars.peek() == Some(&'|') => {
                cell.push('|');
                chars.next();
            }
            '|' => {
                pipes += 1;
                cells.push(String::new());
            }
            char => cell.push(char),
        }
    }
    if pipes == 0 {
        return None;
    }
    if line.starts_with('|') {
        cells.remove(0);
    }
    if line.ends_with('|') && !line.ends_with("\\|") {
        cells.pop();
    }
    let cells: Vec<String> = cells.iter().map(|cell| cell.trim().to_owned()).collect();
    (!cells.is_empty()).then_some(cells)
}

fn align(cell: &str) -> Option<Align> {
    let dashes = cell.strip_prefix(':').unwrap_or(cell);
    let dashes = dashes.strip_suffix(':').unwrap_or(dashes);
    if dashes.is_empty() || dashes.bytes().any(|byte| byte != b'-') {
        return None;
    }
    Some(match (cell.starts_with(':'), cell.ends_with(':')) {
        (true, true) => Align::Center,
        (false, true) => Align::End,
        _ => Align::Start,
    })
}

fn fence(line: &str) -> bool {
    line.trim_start()
        .strip_prefix("```")
        .is_some_and(|tag| !tag.contains('`'))
}

fn block(line: &str) -> Block {
    let body = line.trim_start_matches(' ');
    let indent = line.len() - body.len();
    let hashes = body.chars().take_while(|c| *c == '#').count();
    if (1..=3).contains(&hashes)
        && body[hashes..].starts_with(' ')
        && !body[hashes..].trim().is_empty()
    {
        return Block::Heading(words(body[hashes..].trim()));
    }
    let depth = (indent / 2).min(MAX_DEPTH);
    for bullet in ["- ", "* ", "• "] {
        if let Some(rest) = body.strip_prefix(bullet) {
            return Block::Item {
                depth,
                mark: String::from("•"),
                words: words(rest.trim_start()),
            };
        }
    }
    let digits = body.chars().take_while(char::is_ascii_digit).count();
    if (1..=3).contains(&digits)
        && let Some(rest) = body[digits..]
            .strip_prefix(". ")
            .or_else(|| body[digits..].strip_prefix(") "))
    {
        return Block::Item {
            depth,
            mark: format!("{}.", &body[..digits]),
            words: words(rest.trim_start()),
        };
    }
    Block::Line(words(line.trim_end()))
}

/// Splits a line at its spaces into words, reading `**bold**` and `` `code` `` marks. Code keeps
/// its spaces inside one word. A mark without its pair is left as written.
pub(crate) fn words(line: &str) -> Vec<Word> {
    let marks_code = line.matches('`').count().is_multiple_of(2);
    let marks_bold = outside_code(line, marks_code)
        .matches("**")
        .count()
        .is_multiple_of(2);
    let mut words: Vec<Word> = vec![Vec::new()];
    let mut bold = false;
    let mut code = false;
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        if marks_code && c == '`' {
            code = !code;
            rest = &rest[1..];
            continue;
        }
        if marks_bold && !code && rest.starts_with("**") {
            bold = !bold;
            rest = &rest[2..];
            continue;
        }
        rest = &rest[c.len_utf8()..];
        if c == ' ' && !code {
            words.push(Vec::new());
            continue;
        }
        let word = words.last_mut().expect("a word is always open");
        match word.last_mut() {
            Some(run) if run.bold == bold && run.code == code => run.text.push(c),
            _ => word.push(Run {
                text: c.to_string(),
                bold,
                code,
            }),
        }
    }
    words
}

fn outside_code(line: &str, marks_code: bool) -> String {
    if !marks_code {
        return line.to_owned();
    }
    line.split('`').step_by(2).collect::<Vec<_>>().join(" ")
}

/// A reply drawn block by block, its words drawn by `pen` so the owner can select them.
///
/// A table's columns are as wide as their longest cells while the reply has room. With less
/// room the row shares its width out evenly, and a column takes no more than its longest cell
/// and no less than its longest word, so short columns stay on one line and what they leave goes
/// to the columns of longer text. Widths are measured when the table is laid out, in the text
/// style around it. A table wider than the reply scrolls sideways out to the bubble's edges, so
/// the columns it hides are cut off at an edge and show that they go on. Copied, its cells are
/// parted by tabs and its rows by lines.
pub(crate) fn rich(text: &str, theme: &Theme, pen: &Pen) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(pt(3.))
        .children(blocks(text).into_iter().enumerate().map(|(n, block)| {
            match block {
                Block::Gap => div().h(pt(6.)),
                Block::Line(words) => line(&words, Joint::Newline, theme, pen),
                Block::Heading(words) => line(&words, Joint::Newline, theme, pen)
                    .pt(pt(2.))
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD),
                Block::Item { depth, mark, words } => div()
                    .flex()
                    .gap_2()
                    .pl(pt(depth as f32 * INDENT))
                    .child(
                        div()
                            .flex_none()
                            .min_w(pt(12.))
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
                Block::Code(lines) => div()
                    .my(pt(2.))
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .bg(theme.surface)
                    .font_family(MONO)
                    .text_size(pt(CODE_SIZE))
                    .line_height(pt(19.))
                    .child(prose_in(&lines.join("\n"), Some(pen))),
                Block::Table {
                    columns,
                    head,
                    rows,
                } => table(n, &columns, &head, &rows, theme, pen),
            }
        }))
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
                    row.pt(pt(ROW_PAD)).border_t_1().border_color(theme.line)
                })
                .when(at < last, |row| row.pb(pt(ROW_PAD)));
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
        let measured = window.with_element_state(id, |kept: Option<Columns>, window| {
            let columns = kept
                .filter(|kept| kept.content == content)
                .unwrap_or_else(|| Columns::measure(content, &self.words, count, window));
            (columns.clone(), columns)
        });
        let Columns { wide, least, .. } = measured;
        let pad = |column: usize| {
            let gap = f32::from(pt(CELL_GAP / 2.));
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
                    cell.flex_basis(pt(0.))
                        .flex_grow()
                        .min_w(px(least[column]))
                        .max_w(px(wide[column]))
                        .pl(px(before))
                        .pr(px(after))
                }));
                let missing = count - written;
                shell.when(missing > 0, |shell| {
                    let mut rest = div()
                        .flex_basis(pt(0.))
                        .min_w(px(least_after[written]))
                        .max_w(px(wide_after[written]));
                    rest.style().flex_grow = Some(missing as f32);
                    shell.child(rest)
                })
            });
        let mut scroller = div()
            .id(("table", self.id))
            .mx(pt(-REPLY_PAD))
            .overflow_x_scroll();
        scroller.style().restrict_scroll_to_axis = Some(true);
        let rows = div()
            .px(pt(REPLY_PAD))
            .min_w(px(least_after[0]) + pt(2. * REPLY_PAD))
            .children(rows);
        let mut shown = placed(
            div()
                .my(pt(4.))
                .w(px(wide_after[0]))
                .max_w(relative(1.))
                .child(scroller.child(rows)),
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
            if run.code {
                font.family = MONO.into();
                font_size = pt(CODE_SIZE);
                pad = f32::from(pt(2. * CODE_PAD));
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
    div().child(
        spaced::words().children(words.iter().enumerate().map(|(n, word)| {
            let first = if n == 0 { first } else { Joint::Space };
            let spaced = n < last;
            placed(match word.as_slice() {
                [] => div().w(pt(0.)),
                [run] => drawn(run, theme, pen, first, spaced),
                runs => div()
                    .flex()
                    .items_start()
                    .min_w_0()
                    .children(runs.iter().enumerate().map(|(k, run)| {
                        let joint = if k == 0 { first } else { Joint::Joined };
                        drawn(run, theme, pen, joint, spaced && k + 1 == runs.len()).flex_none()
                    })),
            })
        })),
    )
}

fn drawn(run: &Run, theme: &Theme, pen: &Pen, joint: Joint, spaced: bool) -> Div {
    if run.code {
        return pen
            .word(run.text.clone(), joint, false)
            .px(pt(CODE_PAD))
            .rounded_sm()
            .bg(theme.surface)
            .font_family(MONO)
            .text_size(pt(CODE_SIZE));
    }
    let drawn = pen.word(run.text.clone(), joint, spaced);
    if run.bold {
        drawn.font_weight(FontWeight::BOLD)
    } else {
        drawn
    }
}

/// How far a reply's words sit in from the sides of its bubble.
pub(crate) const REPLY_PAD: f32 = 16.;
const INDENT: f32 = 16.;
const MAX_DEPTH: usize = 3;
const CODE_SIZE: f32 = 12.5;
const CODE_PAD: f32 = 3.;
const CELL_GAP: f32 = 24.;
const ROW_PAD: f32 = 8.;
const ROUNDING: f32 = 1.;

#[cfg(test)]
#[path = "rich.test.rs"]
mod tests;
