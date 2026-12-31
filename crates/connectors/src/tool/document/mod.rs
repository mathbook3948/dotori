//! `read_document`: reads a PDF, Word, or Hangul file as Markdown, by lines like `read_file`,
//! with a marker where each page starts, or finds the lines that match a pattern. A parser process
//! parses only the pages a read needs, and the document cache keeps each parsed page.

mod cache;
mod find;
mod pages;
mod parser;
mod window;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use dotori_core::clock::now_ms;
use dotori_core::tool::quoted;
use dotori_document::Format;
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;

use self::cache::Cache;
use self::pages::Pages;
use self::pages::Source;
use crate::sandbox::Confinement;
use crate::sandbox::Sandbox;
use crate::tool::basic::Files;

/// The name of the tool that reads a document file.
pub const READ_DOCUMENT: &str = "read_document";
const LINE: usize = 4000;
const SHOWN: usize = 256 * 1024;

/// Where read documents are kept and how their parser runs.
#[derive(Clone, Debug, Default)]
pub struct Documents {
    /// The document cache's SQLite file.
    pub cache: PathBuf,
    pub parser: Parser,
}

/// The parser process: a program that serves [`dotori_document::serve`] on its input and
/// output, how long one read may run it, the most memory it may take, in bytes, and the sandbox
/// it runs in where this PC has one.
#[derive(Clone, Debug, Default)]
pub struct Parser {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub limit: Duration,
    pub memory: u64,
    pub sandbox: Option<Arc<Sandbox>>,
}

/// The sandbox a parser runs in for one read, as this PC has it then.
pub(crate) struct Confined {
    pub(crate) sandbox: Arc<Sandbox>,
    pub(crate) confinement: Confinement,
}

impl Parser {
    async fn confined(&self) -> Result<Option<Confined>, String> {
        let Some(sandbox) = &self.sandbox else {
            return Ok(None);
        };
        let ready = sandbox
            .ready()
            .await
            .map_err(|blocked| format!("the document was not read: {blocked}"))?;
        Ok(ready.cloned().map(|confinement| Confined {
            sandbox: Arc::clone(sandbox),
            confinement,
        }))
    }
}

/// The `read_document` tool: documents opened where `files` allows, read through `documents`.
#[derive(Clone, Debug)]
pub struct ReadDocument {
    pub files: Files,
    pub documents: Documents,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DocumentInput {
    pub(crate) path: String,
    #[serde(default)]
    page: Option<usize>,
    #[serde(default)]
    offset: Option<usize>,
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default)]
    find: Option<String>,
    #[serde(default)]
    literal: bool,
    #[serde(default)]
    ignore_case: bool,
    #[serde(default)]
    context: Option<usize>,
}

/// A document file opened for reading: the path the model gave, its format, and its bytes.
pub(crate) struct Opened {
    pub(crate) shown: String,
    pub(crate) format: Format,
    pub(crate) bytes: Vec<u8>,
}

struct Start {
    count: u32,
    page: u32,
    offset: usize,
}

impl ReadDocument {
    /// What the model is told about the tool. A relative path starts in `files`' folder, named
    /// as `folder`, and `on` says where the documents are, when the call chooses that.
    #[must_use]
    pub fn description(folder: &str, on: &str) -> String {
        format!(
            "Read a PDF, Word (DOCX or DOC), or Hangul (HWP or HWPX) document{on} as Markdown, tables \
             included, such as a file fetch_url saved or one the owner sent. Reading one needs no \
             other program. Lines are counted from the first line \
             of `page`, and a `--- N쪽 ---` line marks where each page starts. With `find`, it \
             returns the lines that match instead, as `N쪽 L줄: text`, so you can read around one \
             with `page` N and `offset` L. The text of a scanned page is \
             recognized from its picture, so it can hold misread characters. Use an absolute path; a relative one starts in {folder}."
        )
    }

    /// The tool's input, as JSON Schema.
    #[must_use]
    pub fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "page": { "type": "integer", "minimum": 1, "description": "The page to start from. Default 1." },
                "offset": { "type": "integer", "minimum": 1, "description": "The first line to read or search, counted from the start of `page`." },
                "limit": { "type": "integer", "minimum": 1, "description": "How many lines to read (default 2000), or with `find` how many matches to return (default 100)." },
                "find": { "type": "string", "description": "A regular expression to search the document for, from `page` to the end." },
                "literal": { "type": "boolean", "description": "Search for `find` as plain text, not a regular expression." },
                "ignore_case": { "type": "boolean", "description": "Match `find` without regard to case." },
                "context": { "type": "integer", "minimum": 0, "description": "Lines to show before and after each match. Default 0." }
            },
            "required": ["path"],
            "additionalProperties": false
        })
    }

    /// Reads or searches the document `arguments` names. Every `<next>` tag in what it gives is
    /// dotori's own.
    pub async fn call(&self, arguments: Value) -> Result<String, String> {
        let input: DocumentInput = serde_json::from_value(arguments)
            .map_err(|error| format!("the input does not fit: {error}"))?;
        let confined = self.documents.parser.confined().await?;
        let tool = self.clone();
        tokio::task::spawn_blocking(move || {
            let opened = tool
                .files
                .open_document(&input.path)
                .map_err(|told| told.text())?;
            tool.documents
                .read(&opened, &input, confined.as_ref())
                .map(|text| quoted(&text))
                .map_err(|why| quoted(&why))
        })
        .await
        .map_err(|error| error.to_string())?
    }
}

impl Documents {
    /// Reads the lines `input` asks for from `opened`, or the lines that match its `find`.
    pub(crate) fn read(
        &self,
        opened: &Opened,
        input: &DocumentInput,
        confined: Option<&Confined>,
    ) -> Result<String, String> {
        let mut pages = Pages {
            documents: self,
            confined,
            opened,
            hash: pages::hash(&opened.bytes),
            cache: Cache::open(&self.cache).ok(),
            session: None,
            count: None,
            parsed: BTreeMap::new(),
            now_ms: now_ms(),
            progressed: false,
            kept: false,
        };
        let read = match &input.find {
            Some(pattern) => find::find(&mut pages, &opened.shown, pattern, input),
            None => window::window(&mut pages, &opened.shown, input),
        };
        if pages.kept
            && let Some(cache) = &pages.cache
        {
            cache.tidy(pages.now_ms, cache::MOST);
        }
        read.map_err(|why| format!("could not read {}: {why}", opened.shown))
    }
}

impl Start {
    fn of(
        pages: &mut impl Source,
        shown: &str,
        input: &DocumentInput,
    ) -> Result<Result<Self, String>, String> {
        let count = pages.count()?;
        if count == 0 {
            return Ok(Err(format!("{shown} has no pages, so it has no text")));
        }
        let page = u32::try_from(input.page.unwrap_or(1).max(1)).unwrap_or(u32::MAX);
        if page > count {
            return Err(format!(
                "it has {}; there is no page {page}",
                pages_in(count)
            ));
        }
        Ok(Ok(Self {
            count,
            page,
            offset: input.offset.unwrap_or(1).max(1),
        }))
    }
}

fn pages_in(count: u32) -> String {
    if count == 1 {
        String::from("1 page")
    } else {
        format!("{count} pages")
    }
}

#[cfg(test)]
#[path = "fake.test.rs"]
mod fake;
