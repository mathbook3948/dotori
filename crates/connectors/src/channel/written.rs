//! dotori's Markdown as each chat app reads it. dotori writes one light Markdown everywhere
//! (`dotori_core::markdown`), and a channel sends it in its app's own dialect, so a message reads
//! the same in the app as in the chat window. An image written by its address goes as a link to
//! it, so no app fetches an address the model wrote before anyone clicks it.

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
        let source = lines[span.lines].iter();
        match span.block {
            Block::Table {
                columns,
                head,
                rows,
            } => written.extend(lined_up(&columns, &head, &rows)),
            Block::Code(_) => written.extend(source.map(|line| (*line).to_owned())),
            _ => written.extend(source.map(|line| outside_spans(line, &unimaged))),
        }
    }
    written.join("\n")
}

/// What Slack would read as its own markup, such as `<!channel>`, in a Markdown block.
pub(crate) const SLACK_ESCAPED: [char; 3] = ['&', '<', '>'];

/// The message as Slack's Markdown block reads it. Outside code, the characters Slack reads as
/// its own markup are escaped with a backslash, as Markdown escapes any punctuation, so dotori's
/// words do not read as a mention and the owner still sees `<` and `&` as written. Code is left
/// as written, since a backslash there would show.
pub(crate) fn slack(text: &str) -> String {
    outside_code(text, |part| {
        unimaged(part)
            .chars()
            .flat_map(|char| {
                let escape = SLACK_ESCAPED.contains(&char).then_some('\\');
                escape.into_iter().chain([char])
            })
            .collect()
    })
}

/// The message as Telegram's rich Markdown reads it. Telegram reads a dollar sign as the start of
/// a formula, which dotori never means, so dollars outside code are escaped.
pub(crate) fn telegram(text: &str) -> String {
    outside_code(text, |part| unimaged(part).replace('$', "\\$"))
}

fn unimaged(text: &str) -> String {
    let mut written = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("![") {
        let after = &rest[at + 2..];
        let image = after
            .find("](")
            .is_some_and(|close| after[close..].contains(')'));
        written.push_str(&rest[..at]);
        written.push_str(if image { "[" } else { "![" });
        rest = after;
    }
    written.push_str(rest);
    written
}

fn outside_code(text: &str, escape: impl Fn(&str) -> String) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut written: Vec<String> = Vec::new();
    for span in markdown::spans(text) {
        let source = lines[span.lines].iter();
        match span.block {
            Block::Code(_) => written.extend(source.map(|line| (*line).to_owned())),
            _ => written.extend(source.map(|line| outside_spans(line, &escape))),
        }
    }
    written.join("\n")
}

fn outside_spans(line: &str, escape: &impl Fn(&str) -> String) -> String {
    if !line.matches('`').count().is_multiple_of(2) {
        return escape(line);
    }
    line.split('`')
        .enumerate()
        .map(|(n, part)| {
            if n % 2 == 0 {
                escape(part)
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
