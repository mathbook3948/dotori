//! The light Markdown dotori writes in: headings, lists, bold, italic, strikethrough, inline code,
//! fenced code and tables. Anything else is text as written. The chat window draws these blocks,
//! and each chat channel sends them in its app's own Markdown.

use std::mem;
use std::ops::Range;

/// A stretch of a word written one way.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
}

/// What a space separates. Empty when spaces follow each other, so their width is kept.
pub type Word = Vec<Run>;

/// One block of a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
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
pub type Cell = Vec<Word>;

/// Which side of its column a cell's words keep to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
}

/// A block and the lines of the message it was read from, counted from 0 at each `\n`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub lines: Range<usize>,
    pub block: Block,
}

/// Splits a message into its blocks.
pub fn blocks(text: &str) -> Vec<Block> {
    spans(text).into_iter().map(|span| span.block).collect()
}

/// Splits a message into its blocks, each with the lines it came from. Blank lines before the
/// first block and after the last belong to none.
pub fn spans(text: &str) -> Vec<Span> {
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| line.trim_end_matches('\r').replace('\t', "    "))
        .collect();
    let mut spans: Vec<Span> = Vec::new();
    let mut fenced: Option<(usize, Vec<String>)> = None;
    let mut at = 0;
    while let Some(line) = lines.get(at) {
        let here = at;
        at += 1;
        if fence(line) {
            match fenced.take() {
                Some((from, code)) => spans.push(Span {
                    lines: from..at,
                    block: Block::Code(code),
                }),
                None => fenced = Some((here, Vec::new())),
            }
            continue;
        }
        if let Some((_, code)) = fenced.as_mut() {
            code.push(line.clone());
            continue;
        }
        if line.trim().is_empty() {
            match spans.last_mut() {
                None => {}
                Some(gap) if gap.block == Block::Gap => gap.lines.end = at,
                Some(_) => spans.push(Span {
                    lines: here..at,
                    block: Block::Gap,
                }),
            }
            continue;
        }
        if let Some((block, taken)) = table_at(&lines[here..]) {
            at = here + taken;
            spans.push(Span {
                lines: here..at,
                block,
            });
            continue;
        }
        spans.push(Span {
            lines: here..at,
            block: block(line),
        });
    }
    if let Some((from, mut code)) = fenced {
        while code.last().is_some_and(|line| line.trim().is_empty()) {
            code.pop();
        }
        spans.push(if code.is_empty() {
            Span {
                lines: from..from + 1,
                block: Block::Line(words(&lines[from])),
            }
        } else {
            Span {
                lines: from..from + 1 + code.len(),
                block: Block::Code(code),
            }
        });
    }
    while spans.last().is_some_and(|span| span.block == Block::Gap) {
        spans.pop();
    }
    spans
}

/// How big a message is to the app it goes to: the sum of what each of its characters costs,
/// plus `line` for each line, for an app that also limits how many blocks a message holds.
#[derive(Clone, Copy, Debug)]
pub struct Measure {
    pub char: fn(char) -> usize,
    pub line: usize,
}

impl Measure {
    /// Each character counts one, and a line nothing more.
    pub const CHARS: Measure = Measure { char: one, line: 0 };

    fn of(&self, line: &str) -> usize {
        line.chars().map(self.char).sum::<usize>() + self.line
    }
}

/// Splits a message into messages no bigger than `most`, as `measure` counts them, so each one
/// still reads as the same Markdown. A cut falls between blocks where it can. Fenced code cut in
/// two is closed and opened again, a table cut in two repeats its header, and a line longer than
/// `most` alone is cut where it reaches it. Blank messages are left out.
pub fn pieces(text: &str, most: usize, measure: Measure) -> Vec<String> {
    let lines: Vec<&str> = text
        .split('\n')
        .map(|line| line.trim_end_matches('\r'))
        .collect();
    let mut parts: Vec<Sized> = Vec::new();
    for span in spans(text) {
        let source: Vec<String> = lines[span.lines.clone()]
            .iter()
            .map(|line| (*line).to_owned())
            .collect();
        let whole = Sized::of(source.clone(), measure);
        if whole.size <= most {
            parts.push(whole);
            continue;
        }
        let (opening, inner, closing) = match &span.block {
            Block::Code(code) => (
                vec![source[0].clone()],
                source[1..=code.len()].to_vec(),
                vec![String::from(FENCE)],
            ),
            Block::Table { .. } => (source[..2].to_vec(), source[2..].to_vec(), Vec::new()),
            _ => (Vec::new(), source, Vec::new()),
        };
        let opening = Sized::of(opening, measure);
        let closing = Sized::of(closing, measure);
        let joints =
            usize::from(!opening.lines.is_empty()) + usize::from(!closing.lines.is_empty());
        let frame = opening.size + closing.size + joints;
        let widest = inner
            .iter()
            .flat_map(|line| line.chars())
            .map(measure.char)
            .max()
            .unwrap_or(0);
        let (opening, inner, closing, room) = if frame + measure.line + widest <= most {
            (opening, inner, closing, most - frame)
        } else {
            let all = opening.lines.into_iter().chain(inner).chain(closing.lines);
            (Sized::default(), all.collect(), Sized::default(), most)
        };
        let mut part = Sized::default();
        for line in inner.iter().flat_map(|line| cut(line, room, measure)) {
            let line = Sized::of(vec![line], measure);
            if !part.lines.is_empty() && part.size + 1 + line.size > room {
                parts.push(opening.around(mem::take(&mut part), &closing));
            }
            part.extend(line);
        }
        if !part.lines.is_empty() {
            parts.push(opening.around(part, &closing));
        }
    }
    let mut pieces: Vec<Sized> = Vec::new();
    for part in parts {
        match pieces.last_mut() {
            Some(piece) if piece.size + 1 + part.size <= most => piece.extend(part),
            _ => pieces.push(part),
        }
    }
    pieces
        .into_iter()
        .map(|piece| {
            let blank = |line: &&String| line.trim().is_empty();
            let first = piece.lines.iter().position(|line| !blank(&line));
            let last = piece.lines.iter().rposition(|line| !blank(&line));
            match (first, last) {
                (Some(first), Some(last)) => piece.lines[first..=last].join("\n"),
                _ => String::new(),
            }
        })
        .filter(|piece| !piece.is_empty())
        .collect()
}

#[derive(Debug, Default)]
struct Sized {
    lines: Vec<String>,
    size: usize,
}

impl Sized {
    fn of(lines: Vec<String>, measure: Measure) -> Self {
        let size = lines.iter().map(|line| measure.of(line) + 1).sum::<usize>();
        Self {
            lines,
            size: size.saturating_sub(1),
        }
    }

    fn extend(&mut self, other: Sized) {
        if other.lines.is_empty() {
            return;
        }
        self.size = if self.lines.is_empty() {
            other.size
        } else {
            self.size + 1 + other.size
        };
        self.lines.extend(other.lines);
    }

    fn around(&self, inner: Sized, closing: &Sized) -> Sized {
        let mut framed = Sized {
            lines: self.lines.clone(),
            size: self.size,
        };
        framed.extend(inner);
        framed.extend(Sized {
            lines: closing.lines.clone(),
            size: closing.size,
        });
        framed
    }
}

fn one(_: char) -> usize {
    1
}

fn cut(line: &str, most: usize, measure: Measure) -> Vec<String> {
    let mut cuts = Vec::new();
    let mut current = String::new();
    let mut size = measure.line;
    for char in line.chars() {
        let cost = (measure.char)(char);
        if !current.is_empty() && size + cost > most {
            cuts.push(mem::take(&mut current));
            size = measure.line;
        }
        current.push(char);
        size += cost;
    }
    cuts.push(current);
    cuts
}

/// A line's words as plain text, without their marks.
pub fn plain(words: &[Word]) -> String {
    words
        .iter()
        .map(|word| word.iter().map(|run| run.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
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
        .strip_prefix(FENCE)
        .is_some_and(|tag| !tag.contains('`'))
}

fn block(line: &str) -> Block {
    let body = line.trim_start_matches(' ');
    let indent = line.len() - body.len();
    let hashes = body.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&hashes)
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

/// Splits a line at its spaces into words, reading `**bold**`, `__bold__`, `*italic*`, `_italic_`,
/// `~~strikethrough~~`, and `` `code` `` marks. Code keeps its spaces inside one word. A mark
/// without its pair is left as written.
pub fn words(line: &str) -> Vec<Word> {
    let mut parts = parts_of(line);
    let (opens, closes) = match_delims(&mut parts);
    emit_words(&parts, &opens, &closes)
}

#[derive(Debug)]
enum Part {
    Text(String),
    Code(String),
    Delim {
        ch: char,
        orig: usize,
        rem: usize,
        can_open: bool,
        can_close: bool,
    },
}

#[derive(Clone, Copy, Default)]
struct StyleCounts {
    bold: usize,
    italic: usize,
    strike: usize,
}

fn parts_of(line: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut i = 0;
    let bytes = line.as_bytes();
    while i < line.len() {
        match bytes[i] {
            b'`' => {
                let n = bytes[i..].iter().take_while(|&&b| b == b'`').count();
                if let Some((content_end, next_i)) = find_closing_ticks(line, i + n, n) {
                    let mut inner = &line[i + n..content_end];
                    if inner.len() >= 2
                        && inner.starts_with(' ')
                        && inner.ends_with(' ')
                        && inner.bytes().any(|b| b != b' ')
                    {
                        inner = &inner[1..inner.len() - 1];
                    }
                    parts.push(Part::Code(inner.to_owned()));
                    i = next_i;
                } else {
                    push_text(&mut parts, &line[i..i + n]);
                    i += n;
                }
            }
            b @ (b'*' | b'_' | b'~') => {
                let n = bytes[i..].iter().take_while(|&&x| x == b).count();
                let before = line[..i].chars().next_back();
                let after = line[i + n..].chars().next();
                let (can_open, can_close) = delim_flanking(char::from(b), n, before, after);
                if can_open || can_close {
                    parts.push(Part::Delim {
                        ch: char::from(b),
                        orig: n,
                        rem: n,
                        can_open,
                        can_close,
                    });
                } else {
                    push_text(&mut parts, &line[i..i + n]);
                }
                i += n;
            }
            _ => {
                let start = i;
                while i < line.len() && !matches!(bytes[i], b'`' | b'*' | b'_' | b'~') {
                    i += 1;
                }
                push_text(&mut parts, &line[start..i]);
            }
        }
    }
    parts
}

fn find_closing_ticks(line: &str, from: usize, want: usize) -> Option<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let n = bytes[i..].iter().take_while(|&&b| b == b'`').count();
            if n == want {
                return Some((i, i + n));
            }
            i += n;
        } else {
            i += 1;
        }
    }
    None
}

fn delim_flanking(
    ch: char,
    count: usize,
    before: Option<char>,
    after: Option<char>,
) -> (bool, bool) {
    let before_space = before.is_none_or(char::is_whitespace);
    let after_space = after.is_none_or(char::is_whitespace);
    match ch {
        '*' => (!after_space, !before_space),
        '_' => {
            let is_word = |c: char| c.is_alphanumeric() || c == '_';
            let before_word = before.is_some_and(is_word);
            let after_word = after.is_some_and(is_word);
            (!after_space && !before_word, !before_space && !after_word)
        }
        '~' => (count == 2 && !after_space, count == 2 && !before_space),
        _ => (false, false),
    }
}

fn push_text(parts: &mut Vec<Part>, text: &str) {
    if let Some(Part::Text(last)) = parts.last_mut() {
        last.push_str(text);
    } else {
        parts.push(Part::Text(text.to_owned()));
    }
}

fn match_delims(parts: &mut [Part]) -> (Vec<StyleCounts>, Vec<StyleCounts>) {
    let mut opens = vec![StyleCounts::default(); parts.len()];
    let mut closes = vec![StyleCounts::default(); parts.len()];
    for close_idx in 0..parts.len() {
        while let Part::Delim {
            ch,
            orig: close_orig,
            rem: close_rem,
            can_open: close_open,
            can_close: true,
        } = parts[close_idx]
        {
            if close_rem == 0 {
                break;
            }
            let Some(open_idx) = (0..close_idx).rev().find(|&idx| {
                let Part::Delim {
                    ch: open_ch,
                    orig: open_orig,
                    rem: open_rem,
                    can_open: true,
                    can_close: open_close,
                } = parts[idx]
                else {
                    return false;
                };
                if open_ch != ch || open_rem == 0 {
                    return false;
                }
                if ch != '~'
                    && ((open_close || close_open)
                        && (open_orig + close_orig).is_multiple_of(3)
                        && (!open_orig.is_multiple_of(3) || !close_orig.is_multiple_of(3)))
                {
                    return false;
                }
                has_content(&parts[idx + 1..close_idx])
            }) else {
                break;
            };
            let used = if ch == '~' {
                2
            } else {
                let Part::Delim { rem: open_rem, .. } = parts[open_idx] else {
                    unreachable!("opener was matched above");
                };
                if open_rem >= 2 && close_rem >= 2 {
                    2
                } else {
                    1
                }
            };
            if let Part::Delim { rem, .. } = &mut parts[open_idx] {
                *rem -= used;
            }
            if let Part::Delim { rem, .. } = &mut parts[close_idx] {
                *rem -= used;
            }
            for inner in &mut parts[open_idx + 1..close_idx] {
                if let Part::Delim {
                    can_open,
                    can_close,
                    ..
                } = inner
                {
                    *can_open = false;
                    *can_close = false;
                }
            }
            match (ch, used) {
                ('~', _) => {
                    opens[open_idx].strike += 1;
                    closes[close_idx].strike += 1;
                }
                (_, 2) => {
                    opens[open_idx].bold += 1;
                    closes[close_idx].bold += 1;
                }
                _ => {
                    opens[open_idx].italic += 1;
                    closes[close_idx].italic += 1;
                }
            }
        }
    }
    (opens, closes)
}

fn has_content(parts: &[Part]) -> bool {
    parts.iter().any(|part| match part {
        Part::Text(text) => !text.is_empty(),
        Part::Code(_) => true,
        Part::Delim { rem, .. } => *rem > 0,
    })
}

fn emit_words(parts: &[Part], opens: &[StyleCounts], closes: &[StyleCounts]) -> Vec<Word> {
    let mut words: Vec<Word> = vec![Vec::new()];
    let mut active = StyleCounts::default();
    for (idx, part) in parts.iter().enumerate() {
        active.bold -= closes[idx].bold;
        active.italic -= closes[idx].italic;
        active.strike -= closes[idx].strike;
        match part {
            Part::Text(text) => push_styled(&mut words, text, active),
            Part::Code(code) => {
                let word = words.last_mut().expect("a word is always open");
                word.push(Run {
                    text: code.clone(),
                    bold: false,
                    italic: false,
                    strike: false,
                    code: true,
                });
            }
            Part::Delim { ch, rem, .. } => {
                if *rem > 0 {
                    let literal: String = std::iter::repeat_n(*ch, *rem).collect();
                    push_styled(&mut words, &literal, active);
                }
            }
        }
        active.bold += opens[idx].bold;
        active.italic += opens[idx].italic;
        active.strike += opens[idx].strike;
    }
    words
}

fn push_styled(words: &mut Vec<Word>, text: &str, active: StyleCounts) {
    let bold = active.bold > 0;
    let italic = active.italic > 0;
    let strike = active.strike > 0;
    for c in text.chars() {
        if c == ' ' {
            words.push(Vec::new());
            continue;
        }
        let word = words.last_mut().expect("a word is always open");
        match word.last_mut() {
            Some(run)
                if !run.code
                    && run.bold == bold
                    && run.italic == italic
                    && run.strike == strike =>
            {
                run.text.push(c);
            }
            _ => word.push(Run {
                text: c.to_string(),
                bold,
                italic,
                strike,
                code: false,
            }),
        }
    }
}

const MAX_DEPTH: usize = 3;
const FENCE: &str = "```";

#[cfg(test)]
#[path = "markdown.test.rs"]
mod tests;
