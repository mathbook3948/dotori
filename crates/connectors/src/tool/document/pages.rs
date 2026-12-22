use std::collections::BTreeMap;

use sha2::Digest;
use sha2::Sha256;

use super::Confined;
use super::Documents;
use super::Opened;
use super::cache::Cache;
use super::parser::Session;

/// Where a read takes pages from: how many there are, and the Markdown of each, or none for a page
/// that is left to a later read because this one has parsed for long enough.
pub(crate) trait Source {
    fn count(&mut self) -> Result<u32, String>;
    fn page(&mut self, number: u32) -> Result<Option<String>, String>;
}

/// The pages of one opened document: from the cache when it has them, otherwise from a parser
/// process started on the first page it lacks, keeping each page it parses.
pub(crate) struct Pages<'a> {
    pub(crate) documents: &'a Documents,
    pub(crate) confined: Option<&'a Confined>,
    pub(crate) opened: &'a Opened,
    pub(crate) hash: String,
    pub(crate) cache: Option<Cache>,
    pub(crate) session: Option<Session>,
    pub(crate) count: Option<u32>,
    pub(crate) parsed: BTreeMap<u32, String>,
    pub(crate) now_ms: i64,
    pub(crate) progressed: bool,
    pub(crate) kept: bool,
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

    fn page(&mut self, number: u32) -> Result<Option<String>, String> {
        if let Some(text) = self.parsed.remove(&number) {
            return Ok(Some(text));
        }
        if let Some(text) = self
            .cache
            .as_ref()
            .and_then(|cache| cache.page(&self.hash, number))
        {
            return Ok(Some(text));
        }
        if !self.opened.format.whole() {
            if self.progressed && self.session.as_ref().is_some_and(Session::spent) {
                return Ok(None);
            }
            return self.parse(number).map(Some);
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
        asked
            .map(Some)
            .ok_or_else(|| format!("there is no page {number}"))
    }
}

impl Pages<'_> {
    fn parse(&mut self, number: u32) -> Result<String, String> {
        let text = self.session()?.page(number)?;
        self.progressed = true;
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
                self.confined,
                self.opened.format,
                &self.opened.bytes,
            )?);
        }
        self.session
            .as_mut()
            .ok_or_else(|| String::from("the document parser did not start"))
    }
}

pub(crate) fn hash(bytes: &[u8]) -> String {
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

#[cfg(test)]
#[path = "pages.test.rs"]
mod tests;
