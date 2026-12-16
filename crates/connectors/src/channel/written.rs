//! dotori's Markdown as each chat app reads it. dotori writes one light Markdown everywhere
//! (`dotori_core::markdown`), and a channel sends it in its app's own dialect, so a message reads
//! the same in the app as in the chat window.

use dotori_core::markdown;
use dotori_core::markdown::Align;
use dotori_core::markdown::Block;
use dotori_core::markdown::Cell;
use unicode_width::UnicodeWidthStr;

/// The message as Discord shows it. Discord reads the same Markdown except tables, so each table
/// becomes fenced code with its columns lined up, and everything else stays as written.
pub(crate) fn discord(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut written: Vec<String> = Vec::new();
    for span in markdown::spans(text) {
        match span.block {
            Block::Table {
                columns,
                head,
                rows,
            } => written.extend(lined_up(&columns, &head, &rows)),
            _ => written.extend(lines[span.lines].iter().map(|line| (*line).to_owned())),
        }
    }
    written.join("\n")
}

/// The message as Telegram's rich Markdown reads it. Telegram reads a dollar sign as the start of
/// a formula, which dotori never means, so dollars outside code are escaped.
pub(crate) fn telegram(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut written: Vec<String> = Vec::new();
    for span in markdown::spans(text) {
        let source = lines[span.lines].iter();
        match span.block {
            Block::Code(_) => written.extend(source.map(|line| (*line).to_owned())),
            _ => written.extend(source.map(|line| without_formulas(line))),
        }
    }
    written.join("\n")
}

fn without_formulas(line: &str) -> String {
    if !line.matches('`').count().is_multiple_of(2) {
        return line.replace('$', "\\$");
    }
    line.split('`')
        .enumerate()
        .map(|(n, part)| {
            if n % 2 == 0 {
                part.replace('$', "\\$")
            } else {
                part.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("`")
}

fn lined_up(columns: &[Align], head: &[Cell], rows: &[Vec<Cell>]) -> Vec<String> {
    let texts: Vec<Vec<String>> = std::iter::once(head)
        .chain(rows.iter().map(Vec::as_slice))
        .map(|cells| {
            (0..columns.len())
                .map(|column| {
                    cells
                        .get(column)
                        .map_or_else(String::new, |cell| markdown::plain(cell))
                })
                .collect()
        })
        .collect();
    let widths: Vec<usize> = (0..columns.len())
        .map(|column| {
            texts
                .iter()
                .map(|row| row[column].width())
                .max()
                .unwrap_or(0)
        })
        .collect();
    let row = |cells: &[String]| {
        cells
            .iter()
            .zip(&widths)
            .zip(columns)
            .map(|((cell, width), align)| {
                let room = width - cell.width();
                let (before, after) = match align {
                    Align::Start => (0, room),
                    Align::Center => (room / 2, room - room / 2),
                    Align::End => (room, 0),
                };
                format!("{}{cell}{}", " ".repeat(before), " ".repeat(after))
            })
            .collect::<Vec<_>>()
            .join("  ")
            .trim_end()
            .to_owned()
    };
    let rule = widths
        .iter()
        .map(|width| "-".repeat(*width))
        .collect::<Vec<_>>()
        .join("  ");
    let mut lines = vec![String::from("```"), row(&texts[0]), rule];
    lines.extend(texts[1..].iter().map(|cells| row(cells)));
    lines.push(String::from("```"));
    lines
}

#[cfg(test)]
#[path = "written.test.rs"]
mod tests;
