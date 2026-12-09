//! `read_document`: reads a PDF or DOCX file as Markdown, by lines like `read_file`, with a
//! marker where each page starts. A parser process parses only the pages a read needs, and the
//! document cache keeps each parsed page.

mod cache;
mod parser;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use dotori_document::Format;
use serde::Deserialize;
use sha2::Digest;
use sha2::Sha256;

use self::cache::Cache;
use self::parser::Session;

/// The name of the tool that reads a document file.
pub const READ_DOCUMENT: &str = "read_document";
const LINES: usize = 2000;
const SHOWN: usize = 256 * 1024;
const LINE: usize = 4000;

/// Where read documents are kept and how their parser runs.
#[derive(Clone, Debug)]
pub struct Documents {
    /// The document cache's SQLite file.
    pub cache: PathBuf,
    pub parser: Parser,
}

/// The parser process: a program that serves [`dotori_document::serve`] on its input and
/// output, how long one read may run it, and the most memory it may take, in bytes.
#[derive(Clone, Debug)]
pub struct Parser {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub limit: Duration,
    pub memory: u64,
}

#[derive(Debug, Deserialize)]
pub(crate) struct DocumentInput {
    pub(crate) path: String,
    #[serde(default)]
    page: Option<usize>,
    #[serde(default)]
    offset: Option<usize>,
    #[serde(default)]
    limit: Option<usize>,
}

/// A document file opened for reading: the path the model gave, its format, and its bytes.
pub(crate) struct Opened {
    pub(crate) shown: String,
    pub(crate) format: Format,
    pub(crate) bytes: Vec<u8>,
}

struct Pages<'a> {
    documents: &'a Documents,
    opened: &'a Opened,
    hash: String,
    cache: Option<Cache>,
    session: Option<Session>,
    count: Option<u32>,
    parsed: BTreeMap<u32, String>,
    now_ms: i64,
    kept: bool,
}

impl Documents {
    /// Reads the lines `input` asks for from `opened`.
    pub(crate) fn read(&self, opened: &Opened, input: &DocumentInput) -> Result<String, String> {
        let mut pages = Pages {
            documents: self,
            opened,
            hash: hash(&opened.bytes),
            cache: Cache::open(&self.cache).ok(),
            session: None,
            count: None,
            parsed: BTreeMap::new(),
            now_ms: now_ms(),
            kept: false,
        };
        let read = window(&mut pages, &opened.shown, input);
        if pages.kept
            && let Some(cache) = &pages.cache
        {
            cache.tidy(pages.now_ms, cache::MOST);
        }
        read.map_err(|why| format!("could not read {}: {why}", opened.shown))
    }
}

trait Source {
    fn count(&mut self) -> Result<u32, String>;
    fn page(&mut self, number: u32) -> Result<String, String>;
}

impl Source for Pages<'_> {
    fn count(&mut self) -> Result<u32, String> {
        if let Some(count) = self.count {
            return Ok(count);
        }
        let cached = self
            .cache
            .as_ref()
            .and_then(|cache| cache.pages(&self.hash));
        let count = match cached {
            Some(count) => count,
            None => self.session()?.pages(),
        };
        if let Some(cache) = &self.cache {
            cache.opened(&self.hash, self.opened.format.name(), count, self.now_ms);
        }
        self.count = Some(count);
        Ok(count)
    }

    fn page(&mut self, number: u32) -> Result<String, String> {
        if let Some(text) = self.parsed.remove(&number) {
            return Ok(text);
        }
        if let Some(text) = self
            .cache
            .as_ref()
            .and_then(|cache| cache.page(&self.hash, number))
        {
            return Ok(text);
        }
        if !self.opened.format.whole() {
            return self.parse(number);
        }
        let count = self.count()?;
        let mut asked = None;
        for each in 1..=count {
            let text = self.parse(each)?;
            if each == number {
                asked = Some(text);
            } else if each > number {
                self.parsed.insert(each, text);
            }
        }
        asked.ok_or_else(|| format!("there is no page {number}"))
    }
}

impl Pages<'_> {
    fn parse(&mut self, number: u32) -> Result<String, String> {
        let text = self.session()?.page(number)?;
        if let Some(cache) = &self.cache {
            cache.keep(&self.hash, number, &text);
            self.kept = true;
        }
        Ok(text)
    }

    fn session(&mut self) -> Result<&mut Session, String> {
        if self.session.is_none() {
            self.session = Some(Session::start(
                &self.documents.parser,
                self.opened.format,
                &self.opened.bytes,
            )?);
        }
        self.session
            .as_mut()
            .ok_or_else(|| String::from("the document parser did not start"))
    }
}

fn window(pages: &mut impl Source, shown: &str, input: &DocumentInput) -> Result<String, String> {
    let count = pages.count()?;
    if count == 0 {
        return Ok(format!("{shown} has no pages, so it has no text"));
    }
    let start_page = u32::try_from(input.page.unwrap_or(1).max(1)).unwrap_or(u32::MAX);
    if start_page > count {
        return Err(format!(
            "it has {}; there is no page {start_page}",
            pages_in(count)
        ));
    }
    let offset = input.offset.unwrap_or(1).max(1);
    let limit = input.limit.unwrap_or(LINES).clamp(1, LINES);
    let mut out = String::new();
    let mut lines_shown = 0;
    let mut written = false;
    let mut counted = 0usize;
    let mut next = None;
    let mut stopped = None;
    'pages: for number in start_page..=count {
        let text = match pages.page(number) {
            Ok(text) => text,
            Err(why) if lines_shown > 0 => {
                stopped = Some((number, why));
                break;
            }
            Err(why) => return Err(why),
        };
        if counted + 1 >= offset {
            if lines_shown >= limit || out.len() >= SHOWN {
                next = Some((number, 1));
                break;
            }
            out.push_str(&format!("--- {number}쪽 ---\n"));
        }
        for (at, line) in lines(&text).enumerate() {
            counted += 1;
            if counted < offset {
                continue;
            }
            if lines_shown >= limit || (lines_shown > 0 && out.len() + line.len() >= SHOWN) {
                next = Some((number, at + 1));
                break 'pages;
            }
            out.push_str(line);
            out.push('\n');
            lines_shown += 1;
            written |= !line.trim().is_empty();
        }
    }
    if !written && next.is_none() && stopped.is_none() {
        return Ok(if start_page == 1 && offset == 1 {
            format!(
                "{shown} has no text in its {}, as when its pages are scanned pictures",
                pages_in(count)
            )
        } else {
            format!(
                "{shown} has no text from line {offset} of page {start_page} on; it has {}",
                pages_in(count)
            )
        });
    }
    out.push_str(&match (next, stopped) {
        (_, Some((number, why))) => format!(
            "(reading stopped at page {number}: {why}; {} in all)\n",
            pages_in(count)
        ),
        (Some((number, 1)), None) => {
            format!("({} in all; read on with page {number})\n", pages_in(count))
        }
        (Some((number, line)), None) => {
            format!(
                "({} in all; read on with page {number}, offset {line})\n",
                pages_in(count)
            )
        }
        (None, None) => format!("(the end; {} in all)\n", pages_in(count)),
    });
    Ok(out)
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().flat_map(|line| {
        let mut rest = line;
        let mut first = true;
        std::iter::from_fn(move || {
            if rest.is_empty() && !first {
                return None;
            }
            first = false;
            let cut = rest
                .char_indices()
                .nth(LINE)
                .map_or(rest.len(), |(at, _)| at);
            let (part, after) = rest.split_at(cut);
            rest = after;
            Some(part)
        })
    })
}

fn pages_in(count: u32) -> String {
    if count == 1 {
        String::from("1 page")
    } else {
        format!("{count} pages")
    }
}

fn hash(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(dotori_document::PARSERS.as_bytes());
    hasher.update([0]);
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_millis()).ok())
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
