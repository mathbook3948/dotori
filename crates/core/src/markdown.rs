//! The light Markdown dotori writes in: headings, lists, bold, italic, strikethrough, inline code,
//! fenced code, tables and links. Anything else is text as written. The chat window draws these blocks,
//! and each chat channel sends them in its app's own Markdown.

use std::collections::HashMap;
use std::mem;
use std::net::Ipv4Addr;
use std::ops::Range;

/// A stretch of a word written one way.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    /// The web page the stretch leads to. Always an `https` or `http` address with a plain host, never one
    /// with a user name in it.
    pub link: Option<String>,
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

/// A line's words as plain text, without their marks. A link whose words are not its address is
/// followed by the address in parentheses, since plain text leads nowhere by itself.
pub fn plain(words: &[Word]) -> String {
    let mut text = String::new();
    let mut open: Option<(&str, usize)> = None;
    for (n, word) in words.iter().enumerate() {
        let first = word.first().and_then(|run| run.link.as_deref());
        if n > 0 {
            if first.is_none() || first != open.map(|(link, _)| link) {
                spell_out(&mut text, open.take());
            }
            text.push(' ');
        }
        for run in word {
            let link = run.link.as_deref();
            if link != open.map(|(link, _)| link) {
                spell_out(&mut text, open.take());
                open = link.map(|link| (link, text.len()));
            }
            text.push_str(&run.text);
        }
    }
    spell_out(&mut text, open);
    text
}

fn spell_out(text: &mut String, link: Option<(&str, usize)>) {
    if let Some((link, from)) = link
        && &text[from..] != link
    {
        text.push_str(&format!(" ({link})"));
    }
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

/// Splits a message a person typed into its lines, whose words keep every mark as typed. Only the
/// addresses in them are links.
pub fn typed(text: &str) -> Vec<Vec<Word>> {
    text.split('\n')
        .map(|line| {
            line.trim_end_matches('\r')
                .replace('\t', "    ")
                .split(' ')
                .map(addresses)
                .collect()
        })
        .collect()
}

/// A word a person typed, parted where an address in it starts and ends.
pub fn addresses(word: &str) -> Word {
    let mut runs = Word::new();
    let mut from = 0;
    let mut at = 0;
    while at < word.len() {
        if let Some(address) = address_at(word, at) {
            if from < at {
                runs.push(Run {
                    text: word[from..at].to_owned(),
                    ..Run::default()
                });
            }
            runs.push(Run {
                text: address.to_owned(),
                link: Some(address.to_owned()),
                ..Run::default()
            });
            at += address.len();
            from = at;
        } else {
            at += word[at..].chars().next().map_or(1, char::len_utf8);
        }
    }
    if from < word.len() {
        runs.push(Run {
            text: word[from..].to_owned(),
            ..Run::default()
        });
    }
    runs
}

/// Splits a line at its spaces into words, reading `**bold**`, `__bold__`, `*italic*`, `_italic_`,
/// `~~strikethrough~~`, and `` `code` `` marks, `[words](address)` and `<address>` links, and bare
/// addresses. Code keeps its spaces inside one word. A mark without its pair is left as written,
/// and so is a link whose words name another address or host than the one it leads to.
pub fn words(line: &str) -> Vec<Word> {
    let mut parts = Vec::new();
    read_parts(&mut parts, line, None);
    let (opens, closes) = match_delims(&mut parts);
    emit_words(&parts, &opens, &closes)
}

#[derive(Debug)]
enum Part {
    Text(String, Option<String>),
    Code(String, Option<String>),
    Delim {
        ch: char,
        orig: usize,
        rem: usize,
        can_open: bool,
        can_close: bool,
        link: Option<String>,
    },
}

#[derive(Clone, Copy, Default)]
struct StyleCounts {
    bold: usize,
    italic: usize,
    strike: usize,
}

fn read_parts(parts: &mut Vec<Part>, line: &str, link: Option<&str>) {
    let mut i = 0;
    let bytes = line.as_bytes();
    let pairs = if link.is_none() && line.contains("](") {
        bracket_pairs(line)
    } else {
        HashMap::new()
    };
    let link_owned = || link.map(str::to_owned);
    while i < line.len() {
        if link.is_none() {
            if let Some((said, address, next)) = link_at(line, i, &pairs) {
                read_parts(parts, said, Some(address));
                i = next;
                continue;
            }
            if let Some(address) = address_at(line, i) {
                push_text(parts, address, Some(address));
                i += address.len();
                continue;
            }
        }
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
                    parts.push(Part::Code(inner.to_owned(), link_owned()));
                    i = next_i;
                } else {
                    push_text(parts, &line[i..i + n], link);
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
                        link: link_owned(),
                    });
                } else {
                    push_text(parts, &line[i..i + n], link);
                }
                i += n;
            }
            _ => {
                let len = line[i..].chars().next().map_or(1, char::len_utf8);
                push_text(parts, &line[i..i + len], link);
                i += len;
            }
        }
    }
}

fn link_at<'a>(
    line: &'a str,
    at: usize,
    pairs: &HashMap<usize, usize>,
) -> Option<(&'a str, &'a str, usize)> {
    let rest = &line[at..];
    if let Some(inside) = rest.strip_prefix('<') {
        address_at(line, at + 1)?;
        let end = inside.find(|char: char| char.is_whitespace() || "<>".contains(char))?;
        if !inside[end..].starts_with('>') {
            return None;
        }
        let address = whole_address(&inside[..end])?;
        return Some((address, address, at + end + 2));
    }
    if !rest.starts_with('[') || line[..at].ends_with('!') {
        return None;
    }
    let said_end = *pairs.get(&at)?;
    if said_end - at > LONGEST_REREAD_NAME {
        return None;
    }
    let said = &line[at + 1..said_end];
    let target = &line[said_end + 1..];
    if said.trim().is_empty() || !target.starts_with('(') {
        return None;
    }
    let target_end = *pairs.get(&(said_end + 1))?;
    let inside = line[said_end + 2..target_end].trim();
    let (address, title) = inside.split_once(' ').unwrap_or((inside, ""));
    let title = title.trim();
    let quoted = |mark: char| title.len() > 1 && title.starts_with(mark) && title.ends_with(mark);
    if !title.is_empty() && !quoted('"') && !quoted('\'') {
        return None;
    }
    let address = address
        .strip_prefix('<')
        .and_then(|address| address.strip_suffix('>'))
        .unwrap_or(address);
    let address = whole_address(address)?;
    if names_another_place(said, address) {
        return None;
    }
    Some((said, address, target_end + 1))
}

fn bracket_pairs(line: &str) -> HashMap<usize, usize> {
    let bytes = line.as_bytes();
    let mut pairs = HashMap::new();
    let (mut squares, mut rounds) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'`' => {
                let n = bytes[i..].iter().take_while(|&&b| b == b'`').count();
                i = find_closing_ticks(line, i + n, n).map_or(i + n, |(_, next)| next);
                continue;
            }
            b'[' => squares.push(i),
            b'(' => rounds.push(i),
            b']' => pairs.extend(squares.pop().map(|open| (open, i))),
            b')' => pairs.extend(rounds.pop().map(|open| (open, i))),
            _ => {}
        }
        i += 1;
    }
    pairs
}

fn names_another_place(said: &str, address: &str) -> bool {
    let said: String = said
        .chars()
        .filter(|char| !"*_~`".contains(*char))
        .collect();
    if said.contains("://") {
        let bare: String = address
            .chars()
            .filter(|char| !"*_~`".contains(*char))
            .collect();
        return said.trim() != bare;
    }
    let leads_to = host_of(&address[scheme_of(address).unwrap_or(0)..]).to_ascii_lowercase();
    let leads_to = leads_to.strip_prefix("www.").unwrap_or(&leads_to);
    said.split(|char: char| char.is_whitespace() || "()[]<>{}\"',;|".contains(char))
        .filter_map(named_host)
        .any(|host| host.strip_prefix("www.").unwrap_or(&host) != leads_to)
}

fn named_host(word: &str) -> Option<String> {
    let whole = host_of(word);
    let latin = whole.trim_end_matches(|char: char| !char.is_ascii());
    let host = if latin.contains('.') && !latin.ends_with('.') {
        latin
    } else {
        whole
    };
    let host = host.trim_matches(|char: char| !char.is_alphanumeric());
    let (_, ending) = host.rsplit_once(['.', '。', '．', '｡'])?;
    if host.parse::<Ipv4Addr>().is_ok() {
        return Some(host.to_owned());
    }
    let ending = ending.to_lowercase();
    let a_domain = ending.chars().nth(1).is_some()
        && ending.starts_with(char::is_alphabetic)
        && !FILE_ENDINGS_NO_DOMAIN_HAS.contains(&ending.as_str());
    a_domain.then(|| host.to_lowercase())
}

fn host_of(address: &str) -> &str {
    let end = address.find(['/', '?', '#', ':']).unwrap_or(address.len());
    &address[..end]
}

fn whole_address(text: &str) -> Option<&str> {
    let clean = !text
        .chars()
        .any(|char| char.is_whitespace() || char.is_control() || "<>\"`\\".contains(char));
    (clean && has_plain_host(text)).then_some(text)
}

fn address_at(line: &str, at: usize) -> Option<&str> {
    let rest = &line[at..];
    let before = line[..at].chars().next_back();
    let scheme = scheme_of(rest)?;
    if before.is_some_and(|char| char.is_ascii_alphanumeric()) {
        return None;
    }
    let mut end = rest.len();
    let mut last = ' ';
    let mut in_host = true;
    for (at, char) in rest.char_indices() {
        if in_host && at >= scheme && matches!(char, '/' | '?' | '#') {
            if !has_plain_host(&rest[..at]) {
                return None;
            }
            in_host = false;
        }
        let goes_on = if char.is_ascii() {
            char.is_ascii_graphic() && !"<>\"`\\^{}|*[]".contains(char)
        } else {
            char.is_alphanumeric() && !last.is_ascii_alphanumeric()
        };
        if !goes_on || rest[at..].starts_with("~~") {
            if in_host && goes_on_as_host(&rest[scheme..at], &rest[at..]) {
                return None;
            }
            end = at;
            break;
        }
        last = char;
    }
    let mut address = &rest[..end];
    let mut opened = address.matches('(').count();
    let mut closed = address.matches(')').count();
    while let Some(last) = address.chars().next_back() {
        match last {
            '(' => opened -= 1,
            ')' if closed > opened => closed -= 1,
            last if ".,;:!?'_~".contains(last) => {}
            _ => break,
        }
        address = &address[..address.len() - 1];
    }
    has_plain_host(address).then_some(address)
}

fn goes_on_as_host(host: &str, rest: &str) -> bool {
    if host.contains(['.', ':']) || !rest.starts_with(char::is_alphanumeric) {
        return false;
    }
    let word = rest
        .split(|char: char| char.is_whitespace() || char == '/')
        .next()
        .unwrap_or(rest)
        .trim_end_matches(|char: char| !char.is_alphanumeric());
    !word
        .chars()
        .all(|char| is_host_letter(char) && !char.is_ascii())
}

fn is_host_letter(char: char) -> bool {
    char.is_ascii_alphanumeric() || ('가'..='힣').contains(&char)
}

fn scheme_of(text: &str) -> Option<usize> {
    SCHEMES
        .map(str::len)
        .into_iter()
        .zip(SCHEMES)
        .find_map(|(len, scheme)| text.get(..len)?.eq_ignore_ascii_case(scheme).then_some(len))
}

fn has_plain_host(address: &str) -> bool {
    let Some(scheme) = scheme_of(address) else {
        return false;
    };
    let rest = &address[scheme..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, port) = match rest[..end].split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (&rest[..end], None),
    };
    let plain = host.starts_with(is_host_letter)
        && host
            .chars()
            .all(|char| is_host_letter(char) || char == '.' || char == '-');
    plain && port.is_none_or(|port| port.parse::<u16>().is_ok())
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

fn push_text(parts: &mut Vec<Part>, text: &str, link: Option<&str>) {
    match parts.last_mut() {
        Some(Part::Text(last, leads)) if leads.as_deref() == link => last.push_str(text),
        _ => parts.push(Part::Text(text.to_owned(), link.map(str::to_owned))),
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
            ..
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
                    ..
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
        Part::Text(text, _) => !text.is_empty(),
        Part::Code(..) => true,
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
            Part::Text(text, link) => push_styled(&mut words, text, active, link.as_deref()),
            Part::Code(code, link) => {
                let word = words.last_mut().expect("a word is always open");
                word.push(Run {
                    text: code.clone(),
                    bold: false,
                    italic: false,
                    strike: false,
                    code: true,
                    link: link.clone(),
                });
            }
            Part::Delim { ch, rem, link, .. } => {
                if *rem > 0 {
                    let literal: String = std::iter::repeat_n(*ch, *rem).collect();
                    push_styled(&mut words, &literal, active, link.as_deref());
                }
            }
        }
        active.bold += opens[idx].bold;
        active.italic += opens[idx].italic;
        active.strike += opens[idx].strike;
    }
    words
}

fn push_styled(words: &mut Vec<Word>, text: &str, active: StyleCounts, link: Option<&str>) {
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
                    && run.strike == strike
                    && run.link.as_deref() == link =>
            {
                run.text.push(c);
            }
            _ => word.push(Run {
                text: c.to_string(),
                bold,
                italic,
                strike,
                code: false,
                link: link.map(str::to_owned),
            }),
        }
    }
}

const MAX_DEPTH: usize = 3;
const FENCE: &str = "```";
const SCHEMES: [&str; 2] = ["https://", "http://"];
const LONGEST_REREAD_NAME: usize = 1000;
const FILE_ENDINGS_NO_DOMAIN_HAS: [&str; 19] = [
    "js", "ts", "jsx", "tsx", "json", "toml", "yml", "yaml", "txt", "html", "css", "csv", "pdf",
    "docx", "xlsx", "pptx", "hwp", "png", "jpg",
];

#[cfg(test)]
#[path = "markdown.test.rs"]
mod tests;
