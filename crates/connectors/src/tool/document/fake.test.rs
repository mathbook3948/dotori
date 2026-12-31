use std::path::PathBuf;
use std::time::Duration;

use super::DocumentInput;
use super::Documents;
use super::Parser;
use super::pages::Source;

pub(crate) struct Fake {
    pub(crate) pages: Vec<String>,
    pub(crate) asked: Vec<u32>,
    pub(crate) failing: Option<u32>,
    pub(crate) left: Option<u32>,
}

impl Fake {
    pub(crate) fn new(pages: &[&str]) -> Self {
        Self {
            pages: pages.iter().map(|page| (*page).to_owned()).collect(),
            asked: Vec::new(),
            failing: None,
            left: None,
        }
    }
}

impl Source for Fake {
    fn count(&mut self) -> Result<u32, String> {
        Ok(u32::try_from(self.pages.len()).expect("small"))
    }

    fn page(&mut self, number: u32) -> Result<Option<String>, String> {
        self.asked.push(number);
        if self.failing == Some(number) {
            return Err(String::from("damaged"));
        }
        if self.left.is_some_and(|left| number >= left) {
            return Ok(None);
        }
        Ok(Some(
            self.pages[usize::try_from(number - 1).expect("small")].clone(),
        ))
    }
}

pub(crate) fn input(
    page: Option<usize>,
    offset: Option<usize>,
    limit: Option<usize>,
) -> DocumentInput {
    DocumentInput {
        path: String::from("a.pdf"),
        page,
        offset,
        limit,
        ..DocumentInput::default()
    }
}

pub(crate) fn finding(pattern: &str) -> DocumentInput {
    DocumentInput {
        path: String::from("a.pdf"),
        find: Some(pattern.to_owned()),
        ..DocumentInput::default()
    }
}

/// Documents of a PC that has no parser.
pub(crate) fn no_parser() -> Documents {
    Documents {
        cache: PathBuf::new(),
        parser: Parser {
            program: PathBuf::new(),
            args: Vec::new(),
            limit: Duration::ZERO,
            memory: 0,
            sandbox: None,
        },
    }
}
